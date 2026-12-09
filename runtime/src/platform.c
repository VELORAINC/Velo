/* Operating system helpers: environment, paths, filesystem, and time.
 *
 * These are exported with C ABI signatures so the Velo standard library can
 * declare them with `extern fn` and wrap them in typed Velo functions. Errorful
 * operations return a status code and expose the last result through
 * `velo_fs_status` / `velo_fs_result`.
 */
#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE

#include "velo_rt.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static velo_string velo_empty_string(void) {
    return velo_string_new_copy("", 0);
}

static velo_string velo_owned_string(const char* data) {
    return velo_string_new_copy(data, (int64_t)strlen(data));
}

/* ------------------------------------------------------------------ */
/* Environment                                                         */
/* ------------------------------------------------------------------ */

velo_string velo_env_get(velo_string name) {
    char* key = velo_string_to_cstr(name);
    const char* value = getenv(key);
    free(key);
    return value == NULL ? velo_empty_string() : velo_owned_string(value);
}

int64_t velo_env_has(velo_string name) {
    char* key = velo_string_to_cstr(name);
    const char* value = getenv(key);
    free(key);
    return value == NULL ? 0 : 1;
}

int64_t velo_env_set(velo_string name, velo_string value) {
    char* key = velo_string_to_cstr(name);
    char* val = velo_string_to_cstr(value);
    int ok = setenv(key, val, 1);
    free(key);
    free(val);
    return ok == 0 ? 0 : -1;
}

velo_string velo_env_cwd(void) {
    char buffer[4096];
    if (getcwd(buffer, sizeof(buffer)) == NULL) {
        return velo_empty_string();
    }
    return velo_owned_string(buffer);
}

void velo_env_exit(int64_t code) {
    exit((int)code);
}

static velo_string velo_env_or(const char* name, const char* fallback) {
    const char* value = getenv(name);
    return velo_owned_string(value == NULL ? fallback : value);
}

velo_string velo_env_home(void) {
    return velo_env_or("HOME", "/");
}

velo_string velo_env_xdg_config(void) {
    const char* value = getenv("XDG_CONFIG_HOME");
    if (value != NULL && value[0] != '\0') {
        return velo_owned_string(value);
    }
    const char* home = getenv("HOME");
    char buffer[4096];
    snprintf(buffer, sizeof(buffer), "%s/.config", home == NULL ? "" : home);
    return velo_owned_string(buffer);
}

velo_string velo_env_xdg_data(void) {
    const char* value = getenv("XDG_DATA_HOME");
    if (value != NULL && value[0] != '\0') {
        return velo_owned_string(value);
    }
    const char* home = getenv("HOME");
    char buffer[4096];
    snprintf(buffer, sizeof(buffer), "%s/.local/share", home == NULL ? "" : home);
    return velo_owned_string(buffer);
}

velo_string velo_env_xdg_cache(void) {
    const char* value = getenv("XDG_CACHE_HOME");
    if (value != NULL && value[0] != '\0') {
        return velo_owned_string(value);
    }
    const char* home = getenv("HOME");
    char buffer[4096];
    snprintf(buffer, sizeof(buffer), "%s/.cache", home == NULL ? "" : home);
    return velo_owned_string(buffer);
}

/* Reads /proc/self/cmdline so the program can inspect its arguments without
 * changing the generated `main` signature. */
velo_list velo_env_args(void) {
    velo_list list;
    velo_list_init(&list);
    FILE* file = fopen("/proc/self/cmdline", "rb");
    if (file == NULL) {
        return list;
    }
    char* data = NULL;
    size_t len = 0;
    size_t cap = 0;
    char chunk[512];
    size_t n;
    while ((n = fread(chunk, 1, sizeof(chunk), file)) > 0) {
        if (len + n > cap) {
            cap = cap == 0 ? 1024 : cap * 2;
            while (cap < len + n) {
                cap *= 2;
            }
            data = realloc(data, cap);
            if (data == NULL) {
                fclose(file);
                velo_out_of_memory();
            }
        }
        memcpy(data + len, chunk, n);
        len += n;
    }
    fclose(file);
    if (data == NULL) {
        return list;
    }
    size_t start = 0;
    for (size_t i = 0; i <= len; i++) {
        if (i == len || data[i] == '\0') {
            if (i > start) {
                velo_string arg = velo_string_new_copy(data + start, (int64_t)(i - start));
                velo_list_append(&list, &arg, (int64_t)sizeof(arg));
            }
            start = i + 1;
        }
    }
    free(data);
    return list;
}

/* ------------------------------------------------------------------ */
/* Paths                                                               */
/* ------------------------------------------------------------------ */

velo_string velo_path_join(velo_string a, velo_string b) {
    if (b.len > 0 && b.data[0] == '/') {
        return velo_string_new_copy(b.data, b.len);
    }
    if (a.len == 0) {
        return velo_string_new_copy(b.data, b.len);
    }
    int need_sep = a.data[a.len - 1] != '/';
    int64_t total = a.len + (need_sep ? 1 : 0) + b.len;
    char* buffer = malloc((size_t)total);
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    memcpy(buffer, a.data, (size_t)a.len);
    int64_t at = a.len;
    if (need_sep) {
        buffer[at++] = '/';
    }
    if (b.len > 0) {
        memcpy(buffer + at, b.data, (size_t)b.len);
    }
    velo_string out = velo_string_new_copy(buffer, total);
    free(buffer);
    return out;
}

velo_string velo_path_parent(velo_string path) {
    int64_t end = path.len;
    while (end > 1 && path.data[end - 1] == '/') {
        end -= 1;
    }
    int64_t slash = -1;
    for (int64_t i = end - 1; i >= 0; i--) {
        if (path.data[i] == '/') {
            slash = i;
            break;
        }
    }
    if (slash < 0) {
        return velo_empty_string();
    }
    if (slash == 0) {
        return velo_string_new_copy("/", 1);
    }
    return velo_string_new_copy(path.data, slash);
}

velo_string velo_path_name(velo_string path) {
    int64_t end = path.len;
    while (end > 1 && path.data[end - 1] == '/') {
        end -= 1;
    }
    int64_t slash = -1;
    for (int64_t i = end - 1; i >= 0; i--) {
        if (path.data[i] == '/') {
            slash = i;
            break;
        }
    }
    return velo_string_new_copy(path.data + slash + 1, end - slash - 1);
}

velo_string velo_path_extension(velo_string path) {
    int64_t end = path.len;
    while (end > 1 && path.data[end - 1] == '/') {
        end -= 1;
    }
    int64_t dot = -1;
    for (int64_t i = end - 1; i >= 0; i--) {
        if (path.data[i] == '/') {
            break;
        }
        if (path.data[i] == '.') {
            dot = i;
            break;
        }
    }
    if (dot < 0 || dot + 1 >= end) {
        return velo_empty_string();
    }
    return velo_string_new_copy(path.data + dot + 1, end - dot - 1);
}

/* ------------------------------------------------------------------ */
/* Filesystem                                                          */
/* ------------------------------------------------------------------ */

static int64_t g_fs_status = 0;
static velo_string g_fs_result;

int64_t velo_fs_status(void) {
    return g_fs_status;
}

velo_string velo_fs_result(void) {
    return g_fs_result;
}

int64_t velo_fs_exists(velo_string path) {
    char* cpath = velo_string_to_cstr(path);
    struct stat st;
    int ok = stat(cpath, &st) == 0;
    free(cpath);
    return ok ? 1 : 0;
}

int64_t velo_fs_is_dir(velo_string path) {
    char* cpath = velo_string_to_cstr(path);
    struct stat st;
    int ok = stat(cpath, &st) == 0 && S_ISDIR(st.st_mode);
    free(cpath);
    return ok ? 1 : 0;
}

int64_t velo_fs_is_file(velo_string path) {
    char* cpath = velo_string_to_cstr(path);
    struct stat st;
    int ok = stat(cpath, &st) == 0 && S_ISREG(st.st_mode);
    free(cpath);
    return ok ? 1 : 0;
}

int64_t velo_fs_file_size(velo_string path) {
    char* cpath = velo_string_to_cstr(path);
    struct stat st;
    int ok = stat(cpath, &st) == 0;
    free(cpath);
    return ok ? (int64_t)st.st_size : -1;
}

int64_t velo_fs_read_string(velo_string path) {
    g_fs_status = 0;
    g_fs_result = velo_empty_string();
    char* cpath = velo_string_to_cstr(path);
    FILE* file = fopen(cpath, "rb");
    free(cpath);
    if (file == NULL) {
        g_fs_status = -1;
        return -1;
    }
    if (fseek(file, 0, SEEK_END) != 0) {
        fclose(file);
        g_fs_status = -1;
        return -1;
    }
    long size = ftell(file);
    if (size < 0) {
        fclose(file);
        g_fs_status = -1;
        return -1;
    }
    rewind(file);
    char* buffer = malloc((size_t)(size == 0 ? 1 : size));
    if (buffer == NULL) {
        fclose(file);
        velo_out_of_memory();
    }
    size_t read = size > 0 ? fread(buffer, 1, (size_t)size, file) : 0;
    fclose(file);
    g_fs_result = velo_string_new_copy(buffer, (int64_t)read);
    free(buffer);
    g_fs_status = 0;
    return 0;
}

int64_t velo_fs_write_string(velo_string path, velo_string text) {
    char* cpath = velo_string_to_cstr(path);
    FILE* file = fopen(cpath, "wb");
    free(cpath);
    if (file == NULL) {
        return -1;
    }
    size_t written = text.len > 0 ? fwrite(text.data, 1, (size_t)text.len, file) : 0;
    int ok = fclose(file) == 0 && written == (size_t)text.len;
    return ok ? 0 : -1;
}

int64_t velo_fs_append_string(velo_string path, velo_string text) {
    char* cpath = velo_string_to_cstr(path);
    FILE* file = fopen(cpath, "ab");
    free(cpath);
    if (file == NULL) {
        return -1;
    }
    size_t written = text.len > 0 ? fwrite(text.data, 1, (size_t)text.len, file) : 0;
    int ok = fclose(file) == 0 && written == (size_t)text.len;
    return ok ? 0 : -1;
}

int64_t velo_fs_create_dir(velo_string path) {
    char* cpath = velo_string_to_cstr(path);
    int ok = mkdir(cpath, 0755);
    free(cpath);
    if (ok != 0 && errno == EEXIST) {
        return 0;
    }
    return ok == 0 ? 0 : -1;
}

int64_t velo_fs_create_dir_all(velo_string path) {
    if (path.len == 0) {
        return -1;
    }
    char* cpath = velo_string_to_cstr(path);
    int64_t len = (int64_t)strlen(cpath);
    for (int64_t i = 1; i <= len; i++) {
        if (i == len || cpath[i] == '/') {
            char saved = cpath[i];
            cpath[i] = '\0';
            if (cpath[0] != '\0' && mkdir(cpath, 0755) != 0 && errno != EEXIST) {
                cpath[i] = saved;
                free(cpath);
                return -1;
            }
            cpath[i] = saved;
        }
    }
    free(cpath);
    return 0;
}

int64_t velo_fs_remove_file(velo_string path) {
    char* cpath = velo_string_to_cstr(path);
    int ok = unlink(cpath);
    free(cpath);
    return ok == 0 ? 0 : -1;
}

static int velo_remove_tree(const char* path) {
    struct stat st;
    if (lstat(path, &st) != 0) {
        return -1;
    }
    if (!S_ISDIR(st.st_mode)) {
        return unlink(path);
    }
    DIR* dir = opendir(path);
    if (dir == NULL) {
        return -1;
    }
    struct dirent* entry;
    int ok = 0;
    while ((entry = readdir(dir)) != NULL) {
        if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0) {
            continue;
        }
        char child[4096];
        snprintf(child, sizeof(child), "%s/%s", path, entry->d_name);
        if (velo_remove_tree(child) != 0) {
            ok = -1;
        }
    }
    closedir(dir);
    if (rmdir(path) != 0) {
        ok = -1;
    }
    return ok;
}

int64_t velo_fs_remove_dir_all(velo_string path) {
    char* cpath = velo_string_to_cstr(path);
    int ok = velo_remove_tree(cpath);
    free(cpath);
    return ok == 0 ? 0 : -1;
}

int64_t velo_fs_rename(velo_string from, velo_string to) {
    char* cfrom = velo_string_to_cstr(from);
    char* cto = velo_string_to_cstr(to);
    int ok = rename(cfrom, cto);
    free(cfrom);
    free(cto);
    return ok == 0 ? 0 : -1;
}

static int velo_compare_names(const void* a, const void* b) {
    return strcmp(*(const char* const*)a, *(const char* const*)b);
}

velo_list velo_fs_list_dir(velo_string path) {
    velo_list list;
    velo_list_init(&list);
    char* cpath = velo_string_to_cstr(path);
    DIR* dir = opendir(cpath);
    if (dir == NULL) {
        free(cpath);
        return list;
    }
    char** names = NULL;
    int64_t count = 0;
    int64_t cap = 0;
    struct dirent* entry;
    while ((entry = readdir(dir)) != NULL) {
        if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0) {
            continue;
        }
        if (count == cap) {
            cap = cap == 0 ? 16 : cap * 2;
            names = realloc(names, (size_t)cap * sizeof(char*));
            if (names == NULL) {
                closedir(dir);
                free(cpath);
                velo_out_of_memory();
            }
        }
        names[count++] = strdup(entry->d_name);
    }
    closedir(dir);
    qsort(names, (size_t)count, sizeof(char*), velo_compare_names);
    for (int64_t i = 0; i < count; i++) {
        char child[4096];
        if (strcmp(cpath, "/") == 0) {
            snprintf(child, sizeof(child), "/%s", names[i]);
        } else {
            snprintf(child, sizeof(child), "%s/%s", cpath, names[i]);
        }
        velo_string item = velo_owned_string(child);
        velo_list_append(&list, &item, (int64_t)sizeof(item));
        free(names[i]);
    }
    free(names);
    free(cpath);
    return list;
}

velo_string velo_fs_temp_dir(void) {
    const char* value = getenv("TMPDIR");
    if (value != NULL && value[0] != '\0') {
        return velo_owned_string(value);
    }
    return velo_owned_string("/tmp");
}

/* ------------------------------------------------------------------ */
/* Time                                                                */
/* ------------------------------------------------------------------ */

static int64_t velo_time_ms(clockid_t clock) {
    struct timespec ts;
    if (clock_gettime(clock, &ts) != 0) {
        return 0;
    }
    return (int64_t)ts.tv_sec * 1000 + (int64_t)ts.tv_nsec / 1000000;
}

int64_t velo_time_monotonic_ms(void) {
    return velo_time_ms(CLOCK_MONOTONIC);
}

int64_t velo_time_unix_ms(void) {
    return velo_time_ms(CLOCK_REALTIME);
}

void velo_time_sleep_ms(int64_t ms) {
    if (ms <= 0) {
        return;
    }
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (ms % 1000) * 1000000;
    nanosleep(&ts, NULL);
}

/* ------------------------------------------------------------------ */
/* Processes                                                           */
/* ------------------------------------------------------------------ */

typedef struct {
    pid_t pid;
    int fd;
    char* output;
    size_t len;
    size_t cap;
    int waited;
    int wait_status;
} velo_process;

void* velo_process_start(velo_string program, velo_list args, velo_string cwd) {
    int fds[2];
    if (pipe(fds) != 0) {
        return NULL;
    }
    pid_t pid = fork();
    if (pid < 0) {
        close(fds[0]);
        close(fds[1]);
        return NULL;
    }
    if (pid == 0) {
        dup2(fds[1], STDOUT_FILENO);
        dup2(fds[1], STDERR_FILENO);
        close(fds[0]);
        close(fds[1]);
        if (cwd.len > 0) {
            char* dir = velo_string_to_cstr(cwd);
            if (chdir(dir) != 0) {
                free(dir);
                _exit(127);
            }
            free(dir);
        }
        int argc = 1 + (int)args.len;
        char** argv = malloc((size_t)(argc + 1) * sizeof(char*));
        if (argv == NULL) {
            _exit(127);
        }
        argv[0] = velo_string_to_cstr(program);
        for (int i = 0; i < (int)args.len; i++) {
            velo_string* item = (velo_string*)((char*)args.data + (int64_t)i * args.stride);
            argv[i + 1] = velo_string_to_cstr(*item);
        }
        argv[argc] = NULL;
        execvp(argv[0], argv);
        _exit(127);
    }
    close(fds[1]);
    velo_process* handle = calloc(1, sizeof(velo_process));
    if (handle == NULL) {
        close(fds[0]);
        return NULL;
    }
    handle->pid = pid;
    handle->fd = fds[0];
    return handle;
}

int64_t velo_process_wait(void* raw) {
    velo_process* handle = (velo_process*)raw;
    if (handle == NULL) {
        return -1;
    }
    if (handle->waited) {
        return handle->wait_status;
    }
    char buffer[4096];
    for (;;) {
        ssize_t n = read(handle->fd, buffer, sizeof(buffer));
        if (n > 0) {
            if (handle->len + (size_t)n > handle->cap) {
                size_t next = handle->cap == 0 ? 8192 : handle->cap * 2;
                while (next < handle->len + (size_t)n) {
                    next *= 2;
                }
                char* grown = realloc(handle->output, next);
                if (grown == NULL) {
                    velo_out_of_memory();
                }
                handle->output = grown;
                handle->cap = next;
            }
            memcpy(handle->output + handle->len, buffer, (size_t)n);
            handle->len += (size_t)n;
        } else if (n == 0) {
            break;
        } else if (errno != EINTR) {
            break;
        }
    }
    close(handle->fd);
    handle->fd = -1;
    int status = 0;
    waitpid(handle->pid, &status, 0);
    handle->wait_status = WIFEXITED(status) ? WEXITSTATUS(status)
                                            : 128 + (WIFSIGNALED(status) ? WTERMSIG(status) : 0);
    handle->waited = 1;
    return handle->wait_status;
}

velo_string velo_process_output(void* raw) {
    velo_process* handle = (velo_process*)raw;
    if (handle == NULL || handle->output == NULL) {
        return velo_string_new_copy("", 0);
    }
    return velo_string_new_copy(handle->output, (int64_t)handle->len);
}

int64_t velo_process_kill(void* raw) {
    velo_process* handle = (velo_process*)raw;
    if (handle == NULL || handle->waited) {
        return -1;
    }
    return kill(handle->pid, SIGTERM) == 0 ? 0 : -1;
}

void velo_process_free(void* raw) {
    velo_process* handle = (velo_process*)raw;
    if (handle == NULL) {
        return;
    }
    if (handle->fd >= 0) {
        close(handle->fd);
    }
    free(handle->output);
    free(handle);
}

int64_t velo_ptr_is_null(void* pointer) {
    return pointer == NULL ? 1 : 0;
}

void velo_log(velo_string level, velo_string message) {
    fprintf(stderr, "[%.*s] %.*s\n", (int)level.len, level.data,
            (int)message.len, message.data);
    fflush(stderr);
}

void velo_panic_message(velo_string message) {
    fprintf(stderr, "runtime error: %.*s\n", (int)message.len, message.data);
    fflush(stderr);
    exit(1);
}
