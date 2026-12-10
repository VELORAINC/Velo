/* Strings, formatting, and UTF-8 decoding. */
#include "velo_rt.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static velo_string velo_string_new(const char* data, int64_t len) {
    velo_string s;
    s.data = data;
    s.len = len;
    return s;
}

static velo_string velo_string_copy(const char* data, int64_t len) {
    char* buffer = malloc((size_t)(len == 0 ? 1 : len));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    if (len > 0) {
        memcpy(buffer, data, (size_t)len);
    }
    return velo_string_new(buffer, len);
}

static void velo_format_float(double value, const char* fmt, char* buffer, size_t size) {
    snprintf(buffer, size, fmt, value);
    /* Swift prints floating-point values with a visible fractional part. */
    if (strchr(buffer, '.') == NULL && strchr(buffer, 'e') == NULL
        && strchr(buffer, 'E') == NULL && strchr(buffer, 'n') == NULL
        && strchr(buffer, 'i') == NULL) {
        size_t len = strlen(buffer);
        if (len + 2 < size) {
            buffer[len] = '.';
            buffer[len + 1] = '0';
            buffer[len + 2] = '\0';
        }
    }
}

bool velo_string_eq(velo_string a, velo_string b) {
    if (a.len != b.len) return false;
    if (a.len == 0) return true;
    return memcmp(a.data, b.data, (size_t)a.len) == 0;
}

int32_t velo_string_compare(velo_string a, velo_string b) {
    int64_t min = a.len < b.len ? a.len : b.len;
    int cmp = min > 0 ? memcmp(a.data, b.data, (size_t)min) : 0;
    if (cmp != 0) return cmp < 0 ? -1 : 1;
    if (a.len == b.len) return 0;
    return a.len < b.len ? -1 : 1;
}

/* Decodes the next UTF-8 scalar starting at *cursor and advances the cursor.
 * Malformed sequences yield U+FFFD and advance one byte. */
int32_t velo_string_next_char(velo_string s, int64_t* cursor) {
    int64_t i = *cursor;
    if (i < 0 || i >= s.len) {
        return 0;
    }
    const unsigned char* data = (const unsigned char*)s.data;
    unsigned char c = data[i];
    int32_t cp;
    int64_t advance;
    if (c < 0x80) {
        cp = (int32_t)c;
        advance = 1;
    } else if ((c & 0xE0) == 0xC0 && i + 1 < s.len) {
        cp = ((int32_t)(c & 0x1F) << 6) | (int32_t)(data[i + 1] & 0x3F);
        advance = 2;
    } else if ((c & 0xF0) == 0xE0 && i + 2 < s.len) {
        cp = ((int32_t)(c & 0x0F) << 12)
            | ((int32_t)(data[i + 1] & 0x3F) << 6)
            | (int32_t)(data[i + 2] & 0x3F);
        advance = 3;
    } else if ((c & 0xF8) == 0xF0 && i + 3 < s.len) {
        cp = ((int32_t)(c & 0x07) << 18)
            | ((int32_t)(data[i + 1] & 0x3F) << 12)
            | ((int32_t)(data[i + 2] & 0x3F) << 6)
            | (int32_t)(data[i + 3] & 0x3F);
        advance = 4;
    } else {
        cp = 0xFFFD;
        advance = 1;
    }
    *cursor = i + advance;
    return cp;
}

velo_string velo_string_concat(velo_string a, velo_string b) {
    int64_t len = a.len + b.len;
    char* buffer = malloc((size_t)(len == 0 ? 1 : len));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    if (a.len > 0) memcpy(buffer, a.data, (size_t)a.len);
    if (b.len > 0) memcpy(buffer + a.len, b.data, (size_t)b.len);
    return velo_string_new(buffer, len);
}

velo_string velo_string_new_copy(const char* data, int64_t len) {
    return velo_string_copy(data, len);
}

char* velo_string_to_cstr(velo_string s) {
    char* buffer = malloc((size_t)(s.len + 1));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    if (s.len > 0) {
        memcpy(buffer, s.data, (size_t)s.len);
    }
    buffer[s.len] = '\0';
    return buffer;
}

bool velo_string_has_prefix(velo_string s, velo_string prefix) {
    if (prefix.len > s.len) return false;
    if (prefix.len == 0) return true;
    return memcmp(s.data, prefix.data, (size_t)prefix.len) == 0;
}

bool velo_string_has_suffix(velo_string s, velo_string suffix) {
    if (suffix.len > s.len) return false;
    if (suffix.len == 0) return true;
    return memcmp(s.data + (s.len - suffix.len), suffix.data, (size_t)suffix.len) == 0;
}

bool velo_string_contains(velo_string s, velo_string needle) {
    if (needle.len == 0) return true;
    if (needle.len > s.len) return false;
    int64_t last = s.len - needle.len;
    for (int64_t i = 0; i <= last; i++) {
        if (memcmp(s.data + i, needle.data, (size_t)needle.len) == 0) {
            return true;
        }
    }
    return false;
}

int64_t velo_string_index_of(velo_string s, velo_string needle) {
    if (needle.len == 0) return 0;
    if (needle.len > s.len) return -1;
    int64_t last = s.len - needle.len;
    for (int64_t i = 0; i <= last; i++) {
        if (memcmp(s.data + i, needle.data, (size_t)needle.len) == 0) {
            return i;
        }
    }
    return -1;
}

static velo_string velo_string_map_case(velo_string s, bool upper) {
    char* buffer = malloc((size_t)(s.len == 0 ? 1 : s.len));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    for (int64_t i = 0; i < s.len; i++) {
        char c = s.data[i];
        if (upper && c >= 'a' && c <= 'z') {
            c = (char)(c - 'a' + 'A');
        } else if (!upper && c >= 'A' && c <= 'Z') {
            c = (char)(c - 'A' + 'a');
        }
        buffer[i] = c;
    }
    return velo_string_new(buffer, s.len);
}

velo_string velo_string_uppercase(velo_string s) {
    return velo_string_map_case(s, true);
}

velo_string velo_string_lowercase(velo_string s) {
    return velo_string_map_case(s, false);
}

velo_string velo_string_trim(velo_string s) {
    int64_t start = 0;
    int64_t end = s.len;
    while (start < end) {
        char c = s.data[start];
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
            start += 1;
        } else {
            break;
        }
    }
    while (end > start) {
        char c = s.data[end - 1];
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
            end -= 1;
        } else {
            break;
        }
    }
    return velo_string_copy(s.data + start, end - start);
}

velo_string velo_to_string_int(int64_t value) {
    char buffer[32];
    int n = snprintf(buffer, sizeof(buffer), "%lld", (long long)value);
    return velo_string_copy(buffer, n);
}

velo_string velo_to_string_uint(uint64_t value) {
    char buffer[32];
    int n = snprintf(buffer, sizeof(buffer), "%llu", (unsigned long long)value);
    return velo_string_copy(buffer, n);
}

velo_string velo_to_string_double(double value) {
    char buffer[64];
    velo_format_float(value, "%.15g", buffer, sizeof(buffer));
    return velo_string_copy(buffer, (int64_t)strlen(buffer));
}

velo_string velo_to_string_float(float value) {
    char buffer[64];
    velo_format_float((double)value, "%.7g", buffer, sizeof(buffer));
    return velo_string_copy(buffer, (int64_t)strlen(buffer));
}

velo_string velo_to_string_bool(bool value) {
    return value ? velo_string_new("true", 4) : velo_string_new("false", 5);
}

velo_string velo_to_string_char(int32_t value) {
    char buffer[4];
    uint32_t c = (uint32_t)value;
    int n = 0;
    if (c < 0x80) {
        buffer[n++] = (char)c;
    } else if (c < 0x800) {
        buffer[n++] = (char)(0xC0 | (c >> 6));
        buffer[n++] = (char)(0x80 | (c & 0x3F));
    } else if (c < 0x10000) {
        buffer[n++] = (char)(0xE0 | (c >> 12));
        buffer[n++] = (char)(0x80 | ((c >> 6) & 0x3F));
        buffer[n++] = (char)(0x80 | (c & 0x3F));
    } else {
        buffer[n++] = (char)(0xF0 | (c >> 18));
        buffer[n++] = (char)(0x80 | ((c >> 12) & 0x3F));
        buffer[n++] = (char)(0x80 | ((c >> 6) & 0x3F));
        buffer[n++] = (char)(0x80 | (c & 0x3F));
    }
    return velo_string_copy(buffer, n);
}

int64_t velo_string_byte_len(velo_string s) {
    return s.len;
}

int64_t velo_string_char_count(velo_string s) {
    int64_t cursor = 0;
    int64_t count = 0;
    while (cursor < s.len) {
        int32_t cp = velo_string_next_char(s, &cursor);
        if (cp != 0) {
            count += 1;
        }
    }
    return count;
}

typedef struct {
    uint32_t lo;
    uint32_t hi;
} velo_range;

static int velo_in_ranges(uint32_t cp, const velo_range* ranges, size_t count) {
    size_t lo = 0;
    size_t hi = count;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (cp < ranges[mid].lo) {
            hi = mid;
        } else if (cp > ranges[mid].hi) {
            lo = mid + 1;
        } else {
            return 1;
        }
    }
    return 0;
}

/* Grapheme_Extend (Mn/Mc/Me, variation selectors, emoji modifiers, tags).
 * Sorted by `lo`; this is a practical subset of Unicode 15 used by editors. */
static const velo_range velo_extend_ranges[] = {
    {0x0300, 0x036F}, {0x0483, 0x0489}, {0x0591, 0x05BD}, {0x05BF, 0x05BF},
    {0x05C1, 0x05C2}, {0x05C4, 0x05C5}, {0x05C7, 0x05C7}, {0x0610, 0x061A},
    {0x064B, 0x065F}, {0x0670, 0x0670}, {0x06D6, 0x06DC}, {0x06DF, 0x06E4},
    {0x06E7, 0x06E8}, {0x06EA, 0x06ED}, {0x0711, 0x0711}, {0x0730, 0x074A},
    {0x07A6, 0x07B0}, {0x07EB, 0x07F3}, {0x0816, 0x0819}, {0x081B, 0x0823},
    {0x0825, 0x0827}, {0x0829, 0x082D}, {0x0859, 0x085B}, {0x08D3, 0x08E1},
    {0x08E3, 0x0903}, {0x093A, 0x093C}, {0x093E, 0x094F}, {0x0951, 0x0957},
    {0x0962, 0x0963}, {0x0981, 0x0983}, {0x09BC, 0x09BC}, {0x09BE, 0x09C4},
    {0x09C7, 0x09C8}, {0x09CB, 0x09CD}, {0x09D7, 0x09D7}, {0x09E2, 0x09E3},
    {0x0A01, 0x0A03}, {0x0A3C, 0x0A3C}, {0x0A3E, 0x0A42}, {0x0A47, 0x0A48},
    {0x0A4B, 0x0A4D}, {0x0A51, 0x0A51}, {0x0A70, 0x0A71}, {0x0A75, 0x0A75},
    {0x0A81, 0x0A83}, {0x0ABC, 0x0ABC}, {0x0ABE, 0x0AC5}, {0x0AC7, 0x0AC9},
    {0x0ACB, 0x0ACD}, {0x0AE2, 0x0AE3}, {0x0B01, 0x0B03}, {0x0B3C, 0x0B3C},
    {0x0B3E, 0x0B44}, {0x0B47, 0x0B48}, {0x0B4B, 0x0B4D}, {0x0B56, 0x0B57},
    {0x0B62, 0x0B63}, {0x0B82, 0x0B82}, {0x0BBE, 0x0BC2}, {0x0BC6, 0x0BC8},
    {0x0BCA, 0x0BCD}, {0x0BD7, 0x0BD7}, {0x0C00, 0x0C04}, {0x0C3E, 0x0C44},
    {0x0C46, 0x0C48}, {0x0C4A, 0x0C4D}, {0x0C55, 0x0C56}, {0x0C62, 0x0C63},
    {0x0C81, 0x0C83}, {0x0CBC, 0x0CBC}, {0x0CBE, 0x0CC4}, {0x0CC6, 0x0CC8},
    {0x0CCA, 0x0CCD}, {0x0CD5, 0x0CD6}, {0x0CE2, 0x0CE3}, {0x0D00, 0x0D03},
    {0x0D3B, 0x0D3C}, {0x0D3E, 0x0D44}, {0x0D46, 0x0D48}, {0x0D4A, 0x0D4D},
    {0x0D57, 0x0D57}, {0x0D62, 0x0D63}, {0x0D81, 0x0D83}, {0x0DCA, 0x0DCA},
    {0x0DCF, 0x0DD4}, {0x0DD6, 0x0DD6}, {0x0DD8, 0x0DDF}, {0x0DF2, 0x0DF3},
    {0x0E31, 0x0E31}, {0x0E34, 0x0E3A}, {0x0E47, 0x0E4E}, {0x0EB1, 0x0EB1},
    {0x0EB4, 0x0EBC}, {0x0EC8, 0x0ECD}, {0x0F18, 0x0F19}, {0x0F35, 0x0F35},
    {0x0F37, 0x0F37}, {0x0F39, 0x0F39}, {0x0F3E, 0x0F3F}, {0x0F71, 0x0F84},
    {0x0F86, 0x0F87}, {0x0F8D, 0x0F97}, {0x0F99, 0x0FBC}, {0x0FC6, 0x0FC6},
    {0x102B, 0x103E}, {0x1056, 0x1059}, {0x105E, 0x1060}, {0x1062, 0x1064},
    {0x1067, 0x106D}, {0x1071, 0x1074}, {0x1082, 0x108D}, {0x108F, 0x108F},
    {0x109A, 0x109D}, {0x135D, 0x135F}, {0x1712, 0x1714}, {0x1732, 0x1734},
    {0x1752, 0x1753}, {0x1772, 0x1773}, {0x17B4, 0x17D3}, {0x17DD, 0x17DD},
    {0x180B, 0x180D}, {0x1885, 0x1886}, {0x18A9, 0x18A9}, {0x1920, 0x192B},
    {0x1930, 0x193B}, {0x1A17, 0x1A1B}, {0x1A55, 0x1A5E}, {0x1A60, 0x1A7C},
    {0x1A7F, 0x1A7F}, {0x1AB0, 0x1ACE}, {0x1B00, 0x1B04}, {0x1B34, 0x1B44},
    {0x1B6B, 0x1B73}, {0x1B80, 0x1B82}, {0x1BA1, 0x1BAD}, {0x1BE6, 0x1BF3},
    {0x1C24, 0x1C37}, {0x1CD0, 0x1CD2}, {0x1CD4, 0x1CE8}, {0x1CED, 0x1CED},
    {0x1CF4, 0x1CF4}, {0x1CF7, 0x1CF9}, {0x1DC0, 0x1DFF}, {0x20D0, 0x20F0},
    {0x2CEF, 0x2CF1}, {0x2D7F, 0x2D7F}, {0x2DE0, 0x2DFF}, {0x302A, 0x302F},
    {0x3099, 0x309A}, {0xA66F, 0xA672}, {0xA674, 0xA67D}, {0xA69E, 0xA69F},
    {0xA6F0, 0xA6F1}, {0xA802, 0xA802}, {0xA806, 0xA806}, {0xA80B, 0xA80B},
    {0xA823, 0xA827}, {0xA880, 0xA881}, {0xA8B4, 0xA8C5}, {0xA8E0, 0xA8F1},
    {0xA926, 0xA92D}, {0xA947, 0xA953}, {0xA980, 0xA983}, {0xA9B3, 0xA9C0},
    {0xA9E5, 0xA9E5}, {0xAA29, 0xAA36}, {0xAA43, 0xAA43}, {0xAA4C, 0xAA4D},
    {0xAA7B, 0xAA7D}, {0xAAB0, 0xAAB0}, {0xAAB2, 0xAAB4}, {0xAAB7, 0xAAB8},
    {0xAABE, 0xAABF}, {0xAAC1, 0xAAC1}, {0xAAEB, 0xAAEF}, {0xAAF5, 0xAAF6},
    {0xABE3, 0xABEA}, {0xABEC, 0xABED}, {0xFB1E, 0xFB1E}, {0xFE00, 0xFE0F},
    {0xFE20, 0xFE2F}, {0xFE33, 0xFE34}, {0xFE4D, 0xFE4F}, {0xFF9E, 0xFF9F},
    {0x101FD, 0x101FD}, {0x102E0, 0x102E0}, {0x10376, 0x1037A},
    {0x10A01, 0x10A03}, {0x10A05, 0x10A06}, {0x10A0C, 0x10A0F},
    {0x10A38, 0x10A3A}, {0x10A3F, 0x10A3F}, {0x11000, 0x11002},
    {0x11038, 0x11046}, {0x1107F, 0x11082}, {0x110B0, 0x110BA},
    {0x11100, 0x11102}, {0x11127, 0x11134}, {0x11145, 0x11146},
    {0x11173, 0x11173}, {0x11180, 0x11182}, {0x111B3, 0x111C0},
    {0x1122C, 0x11237}, {0x1123E, 0x1123E}, {0x112DF, 0x112EA},
    {0x11300, 0x11303}, {0x1133B, 0x1133C}, {0x1133E, 0x11344},
    {0x11347, 0x11348}, {0x1134B, 0x1134D}, {0x11357, 0x11357},
    {0x11362, 0x11363}, {0x11435, 0x11446}, {0x114B0, 0x114C3},
    {0x115AF, 0x115B5}, {0x115B8, 0x115C0}, {0x11630, 0x11640},
    {0x116AB, 0x116B7}, {0x1171D, 0x1172B}, {0x11A01, 0x11A0A},
    {0x11A33, 0x11A39}, {0x11A3B, 0x11A3E}, {0x11A47, 0x11A47},
    {0x11A51, 0x11A5B}, {0x11A8A, 0x11A99}, {0x11C2F, 0x11C36},
    {0x11C38, 0x11C3F}, {0x11C92, 0x11CA7}, {0x11CA9, 0x11CB6},
    {0x11D31, 0x11D36}, {0x11D3A, 0x11D3A}, {0x11D3C, 0x11D3D},
    {0x11D3F, 0x11D45}, {0x11D47, 0x11D47}, {0x16AF0, 0x16AF4},
    {0x16B30, 0x16B36}, {0x16F51, 0x16F87}, {0x16F8F, 0x16F92},
    {0x1BC9D, 0x1BC9E}, {0x1D165, 0x1D169}, {0x1D16D, 0x1D172},
    {0x1D17B, 0x1D182}, {0x1D185, 0x1D18B}, {0x1D1AA, 0x1D1AD},
    {0x1D242, 0x1D244}, {0x1DA00, 0x1DA36}, {0x1DA3B, 0x1DA6C},
    {0x1DA75, 0x1DA75}, {0x1DA84, 0x1DA84}, {0x1DA9B, 0x1DA9F},
    {0x1DAA1, 0x1DAAF}, {0x1E000, 0x1E006}, {0x1E008, 0x1E018},
    {0x1E01B, 0x1E021}, {0x1E023, 0x1E024}, {0x1E026, 0x1E02A},
    {0x1E130, 0x1E136}, {0x1E2EC, 0x1E2EF}, {0x1E8D0, 0x1E8D6},
    {0x1E944, 0x1E94A}, {0xE0020, 0xE007F}, {0xE0100, 0xE01EF},
    {0x1F3FB, 0x1F3FF}
};

static const velo_range velo_wide_ranges[] = {
    {0x1100, 0x115F}, {0x2329, 0x232A}, {0x2E80, 0x303E}, {0x3041, 0x33FF},
    {0x3400, 0x4DBF}, {0x4E00, 0x9FFF}, {0xA000, 0xA4CF}, {0xA960, 0xA97F},
    {0xAC00, 0xD7A3}, {0xF900, 0xFAFF}, {0xFE10, 0xFE19}, {0xFE30, 0xFE6F},
    {0xFF00, 0xFF60}, {0xFFE0, 0xFFE6}, {0x1B000, 0x1B2FF},
    {0x1F000, 0x1F1FF}, {0x1F200, 0x1F320}, {0x1F32D, 0x1F335},
    {0x1F337, 0x1F37C}, {0x1F37E, 0x1F393}, {0x1F3A0, 0x1F3CA},
    {0x1F3CF, 0x1F3D3}, {0x1F3E0, 0x1F3F0}, {0x1F3F4, 0x1F3F4},
    {0x1F3F8, 0x1F43E}, {0x1F440, 0x1F440}, {0x1F442, 0x1F4FC},
    {0x1F4FF, 0x1F53D}, {0x1F54B, 0x1F54E}, {0x1F550, 0x1F567},
    {0x1F57A, 0x1F57A}, {0x1F595, 0x1F596}, {0x1F5A4, 0x1F5A4},
    {0x1F5FB, 0x1F64F}, {0x1F680, 0x1F6C5}, {0x1F6CC, 0x1F6CC},
    {0x1F6D0, 0x1F6D2}, {0x1F6D5, 0x1F6D7}, {0x1F6EB, 0x1F6EC},
    {0x1F6F4, 0x1F6FC}, {0x1F7E0, 0x1F7EB}, {0x1F90C, 0x1F93A},
    {0x1F93C, 0x1F945}, {0x1F947, 0x1F978}, {0x1F97A, 0x1F9CB},
    {0x1F9CD, 0x1F9FF}, {0x1FA70, 0x1FAFF}, {0x20000, 0x3FFFD}
};

static const velo_range velo_ext_pict_ranges[] = {
    {0x00A9, 0x00A9}, {0x00AE, 0x00AE}, {0x203C, 0x203C}, {0x2049, 0x2049},
    {0x2122, 0x2122}, {0x2139, 0x2139}, {0x2194, 0x21AA}, {0x231A, 0x231B},
    {0x2328, 0x2328}, {0x23CF, 0x23CF}, {0x23E9, 0x23F3}, {0x23F8, 0x23FA},
    {0x24C2, 0x24C2}, {0x25AA, 0x25AB}, {0x25B6, 0x25B6}, {0x25C0, 0x25C0},
    {0x25FB, 0x25FE}, {0x2600, 0x27BF}, {0x2934, 0x2935}, {0x2B05, 0x2B07},
    {0x2B1B, 0x2B1C}, {0x2B50, 0x2B50}, {0x2B55, 0x2B55}, {0x3030, 0x3030},
    {0x303D, 0x303D}, {0x3297, 0x3297}, {0x3299, 0x3299},
    {0x1F000, 0x1FAFF}, {0x1FC00, 0x1FFFD}
};

static int velo_cp_is_extend(uint32_t cp) {
    return velo_in_ranges(cp, velo_extend_ranges,
                          sizeof(velo_extend_ranges) / sizeof(velo_extend_ranges[0]));
}

static int velo_cp_is_wide(uint32_t cp) {
    return velo_in_ranges(cp, velo_wide_ranges,
                          sizeof(velo_wide_ranges) / sizeof(velo_wide_ranges[0]));
}

static int velo_cp_is_ext_pict(uint32_t cp) {
    return velo_in_ranges(cp, velo_ext_pict_ranges,
                          sizeof(velo_ext_pict_ranges) / sizeof(velo_ext_pict_ranges[0]));
}

static int velo_cp_is_ri(uint32_t cp) {
    return cp >= 0x1F1E6 && cp <= 0x1F1FF;
}

static int velo_cp_is_prepend(uint32_t cp) {
    return (cp >= 0x0600 && cp <= 0x0605) || cp == 0x06DD || cp == 0x070F
        || cp == 0x0890 || cp == 0x0891 || cp == 0x08E2 || cp == 0x0D4E
        || cp == 0x110BD || cp == 0x110CD || (cp >= 0x111C2 && cp <= 0x111C3)
        || cp == 0x1193F || cp == 0x11941 || cp == 0x11A3A
        || (cp >= 0x11A84 && cp <= 0x11A89) || cp == 0x11D46;
}

static int velo_cp_is_hangul_l(uint32_t cp) {
    return cp >= 0x1100 && cp <= 0x115F;
}
static int velo_cp_is_hangul_v(uint32_t cp) {
    return cp >= 0x1160 && cp <= 0x11A7;
}
static int velo_cp_is_hangul_t(uint32_t cp) {
    return cp >= 0x11A8 && cp <= 0x11FF;
}
static int velo_cp_is_hangul_lv(uint32_t cp) {
    return cp >= 0xAC00 && cp <= 0xD7A3 && ((cp - 0xAC00) % 28) == 0;
}
static int velo_cp_is_hangul_lvt(uint32_t cp) {
    return cp >= 0xAC00 && cp <= 0xD7A3 && ((cp - 0xAC00) % 28) != 0;
}

static int velo_cp_width(uint32_t cp) {
    if (cp == 0) return 0;
    if (cp < 32 || (cp >= 0x7F && cp < 0xA0)) return 0;
    if (cp == 0x200B || cp == 0x200C || cp == 0x200D || cp == 0x2060
        || cp == 0xFEFF) {
        return 0;
    }
    if (velo_cp_is_extend(cp)) return 0;
    if (cp == 0x00AD) return 0;
    if (cp >= 0x1160 && cp <= 0x11FF) return 0;
    if (cp >= 0x1F1E6 && cp <= 0x1F1FF) return 2;
    if (velo_cp_is_ext_pict(cp)) return 2;
    if (velo_cp_is_wide(cp)) return 2;
    return 1;
}

/* Advances `*cursor` to the end of the next extended grapheme cluster. */
static void velo_string_next_grapheme(velo_string s, int64_t* cursor) {
    int64_t pos = *cursor;
    if (pos < 0 || pos >= s.len) {
        *cursor = s.len;
        return;
    }
    int32_t first = velo_string_next_char(s, &pos);
    if (first == 0) {
        *cursor = s.len;
        return;
    }
    uint32_t cp = (uint32_t)first;
    uint32_t prev = cp;
    int ri_count = velo_cp_is_ri(cp) ? 1 : 0;

    /* CRLF is a single cluster. */
    if (cp == '\r' && pos < s.len && s.data[pos] == '\n') {
        *cursor = pos + 1;
        return;
    }

    while (pos < s.len) {
        int64_t probe = pos;
        int32_t next_raw = velo_string_next_char(s, &probe);
        uint32_t next = (uint32_t)next_raw;
        if (next == 0) break;

        int take = 0;
        if (velo_cp_is_extend(next)) {
            take = 1;
        } else if (prev == 0x200D && velo_cp_is_ext_pict(next)) {
            take = 1;
        } else if (next == 0x200D) {
            take = 1;
        } else if (velo_cp_is_prepend(prev)) {
            take = 1;
        } else if (velo_cp_is_hangul_l(prev) && (velo_cp_is_hangul_l(next)
                   || velo_cp_is_hangul_v(next) || velo_cp_is_hangul_lv(next)
                   || velo_cp_is_hangul_lvt(next))) {
            take = 1;
        } else if ((velo_cp_is_hangul_lv(prev) || velo_cp_is_hangul_v(prev))
                   && (velo_cp_is_hangul_v(next) || velo_cp_is_hangul_t(next))) {
            take = 1;
        } else if ((velo_cp_is_hangul_lvt(prev) || velo_cp_is_hangul_t(prev))
                   && velo_cp_is_hangul_t(next)) {
            take = 1;
        } else if (velo_cp_is_ri(next) && ri_count == 1) {
            take = 1;
            ri_count += 1;
        }

        if (!take) break;
        pos = probe;
        prev = next;
    }
    *cursor = pos;
}

int64_t velo_string_display_width(velo_string s) {
    int64_t cursor = 0;
    int64_t width = 0;
    while (cursor < s.len) {
        int64_t end = cursor;
        velo_string_next_grapheme(s, &end);
        int64_t probe = cursor;
        int cluster_width = 0;
        while (probe < end) {
            int32_t cp = velo_string_next_char(s, &probe);
            int w = velo_cp_width((uint32_t)cp);
            if (w > cluster_width) {
                cluster_width = w;
            }
        }
        if (end <= cursor) {
            end = cursor + 1;
        }
        width += cluster_width;
        cursor = end;
    }
    return width;
}

int64_t velo_string_grapheme_count(velo_string s) {
    int64_t cursor = 0;
    int64_t count = 0;
    while (cursor < s.len) {
        int64_t before = cursor;
        velo_string_next_grapheme(s, &cursor);
        if (cursor <= before) {
            break;
        }
        count += 1;
    }
    return count;
}

int64_t velo_string_grapheme_to_byte(velo_string s, int64_t grapheme_index) {
    if (grapheme_index < 0) return -1;
    int64_t cursor = 0;
    int64_t index = 0;
    while (cursor < s.len) {
        if (index == grapheme_index) {
            return cursor;
        }
        velo_string_next_grapheme(s, &cursor);
        index += 1;
    }
    return grapheme_index == index ? s.len : -1;
}

int64_t velo_string_byte_to_grapheme(velo_string s, int64_t byte_index) {
    if (byte_index < 0 || byte_index > s.len) return -1;
    int64_t cursor = 0;
    int64_t index = 0;
    while (cursor < byte_index && cursor < s.len) {
        velo_string_next_grapheme(s, &cursor);
        index += 1;
    }
    return index;
}

int64_t velo_string_is_valid_utf8(velo_string s) {
    int64_t i = 0;
    while (i < s.len) {
        unsigned char c = (unsigned char)s.data[i];
        int need;
        uint32_t cp;
        if (c < 0x80) { i += 1; continue; }
        if ((c & 0xE0) == 0xC0) { need = 1; cp = c & 0x1F; }
        else if ((c & 0xF0) == 0xE0) { need = 2; cp = c & 0x0F; }
        else if ((c & 0xF8) == 0xF0) { need = 3; cp = c & 0x07; }
        else { return 0; }
        if (i + need >= s.len) {
            return 0;
        }
        for (int k = 1; k <= need; k++) {
            unsigned char cc = (unsigned char)s.data[i + k];
            if ((cc & 0xC0) != 0x80) return 0;
            cp = (cp << 6) | (cc & 0x3F);
        }
        if ((need == 1 && cp < 0x80) || (need == 2 && cp < 0x800)
            || (need == 3 && cp < 0x10000) || cp > 0x10FFFF
            || (cp >= 0xD800 && cp <= 0xDFFF)) {
            return 0;
        }
        i += need + 1;
    }
    return 1;
}

velo_string velo_string_substring(velo_string s, int64_t start, int64_t len) {
    if (start < 0) start = 0;
    if (start > s.len) start = s.len;
    if (len < 0) len = 0;
    if (start + len > s.len) len = s.len - start;
    /* Strings are immutable and never freed, so a slice can safely share the
     * backing bytes. This keeps cursor/slice operations zero-copy. */
    return velo_string_new(s.data + start, len);
}

velo_string velo_string_replace(velo_string s, velo_string from, velo_string to) {
    if (from.len == 0) {
        return velo_string_new_copy(s.data, s.len);
    }
    int64_t count = 0;
    for (int64_t i = 0; i + from.len <= s.len;) {
        if (memcmp(s.data + i, from.data, (size_t)from.len) == 0) {
            count += 1;
            i += from.len;
        } else {
            i += 1;
        }
    }
    int64_t out_len = s.len + count * (to.len - from.len);
    if (out_len < 0) out_len = 0;
    char* buffer = malloc((size_t)(out_len == 0 ? 1 : out_len));
    if (buffer == NULL) velo_out_of_memory();
    int64_t at = 0;
    for (int64_t i = 0; i < s.len;) {
        if (i + from.len <= s.len && memcmp(s.data + i, from.data, (size_t)from.len) == 0) {
            if (to.len > 0) memcpy(buffer + at, to.data, (size_t)to.len);
            at += to.len;
            i += from.len;
        } else {
            buffer[at++] = s.data[i++];
        }
    }
    velo_string out = velo_string_new_copy(buffer, at);
    free(buffer);
    return out;
}

velo_list velo_string_split(velo_string s, velo_string sep) {
    velo_list list;
    velo_list_init(&list);
    if (sep.len == 0) {
        velo_string whole = velo_string_new_copy(s.data, s.len);
        velo_list_append(&list, &whole, (int64_t)sizeof(velo_string));
        return list;
    }
    int64_t start = 0;
    for (int64_t i = 0; i + sep.len <= s.len;) {
        if (memcmp(s.data + i, sep.data, (size_t)sep.len) == 0) {
            velo_string part = velo_string_new_copy(s.data + start, i - start);
            velo_list_append(&list, &part, (int64_t)sizeof(velo_string));
            i += sep.len;
            start = i;
        } else {
            i += 1;
        }
    }
    velo_string last = velo_string_new_copy(s.data + start, s.len - start);
    velo_list_append(&list, &last, (int64_t)sizeof(velo_string));
    return list;
}

typedef struct {
    char* data;
    int64_t len;
    int64_t cap;
} velo_builder;

void* velo_builder_new(void) {
    velo_builder* b = calloc(1, sizeof(velo_builder));
    if (b == NULL) velo_out_of_memory();
    return b;
}

void velo_builder_append(void* raw, velo_string text) {
    velo_builder* b = (velo_builder*)raw;
    if (b == NULL || text.len <= 0) return;
    if (b->len + text.len > b->cap) {
        int64_t next = b->cap == 0 ? 64 : b->cap * 2;
        while (next < b->len + text.len) next *= 2;
        char* grown = realloc(b->data, (size_t)next);
        if (grown == NULL) velo_out_of_memory();
        b->data = grown;
        b->cap = next;
    }
    memcpy(b->data + b->len, text.data, (size_t)text.len);
    b->len += text.len;
}

velo_string velo_builder_build(void* raw) {
    velo_builder* b = (velo_builder*)raw;
    if (b == NULL) return velo_string_new_copy("", 0);
    return velo_string_new_copy(b->data == NULL ? "" : b->data, b->len);
}

void velo_builder_free(void* raw) {
    velo_builder* b = (velo_builder*)raw;
    if (b == NULL) return;
    free(b->data);
    free(b);
}

int64_t velo_builder_len(void* raw) {
    velo_builder* b = (velo_builder*)raw;
    return b == NULL ? 0 : b->len;
}

int64_t velo_string_char_to_byte(velo_string s, int64_t char_index) {
    if (char_index < 0) return -1;
    int64_t cursor = 0;
    int64_t index = 0;
    while (cursor < s.len) {
        if (index == char_index) {
            return cursor;
        }
        velo_string_next_char(s, &cursor);
        index += 1;
    }
    return char_index == index ? s.len : -1;
}

int64_t velo_string_byte_to_char(velo_string s, int64_t byte_index) {
    if (byte_index < 0) return -1;
    if (byte_index > s.len) return -1;
    int64_t cursor = 0;
    int64_t index = 0;
    while (cursor < byte_index && cursor < s.len) {
        velo_string_next_char(s, &cursor);
        index += 1;
    }
    return index;
}

int64_t velo_string_line_count(velo_string s) {
    int64_t lines = 1;
    for (int64_t i = 0; i < s.len; i++) {
        if (s.data[i] == '\n') {
            lines += 1;
        }
    }
    return lines;
}

velo_string velo_string_line_at(velo_string s, int64_t line) {
    if (line < 0) return velo_string_new_copy("", 0);
    int64_t current = 0;
    int64_t start = 0;
    for (int64_t i = 0; i <= s.len; i++) {
        if (i == s.len || s.data[i] == '\n') {
            if (current == line) {
                int64_t end = i;
                if (end > start && s.data[end - 1] == '\r') {
                    end -= 1;
                }
                return velo_string_new_copy(s.data + start, end - start);
            }
            current += 1;
            start = i + 1;
        }
    }
    return velo_string_new_copy("", 0);
}

int64_t velo_string_is_ascii(velo_string s) {
    for (int64_t i = 0; i < s.len; i++) {
        if ((unsigned char)s.data[i] >= 0x80) {
            return 0;
        }
    }
    return 1;
}

int64_t velo_string_is_rtl(velo_string s) {
    int64_t cursor = 0;
    while (cursor < s.len) {
        int32_t cp = velo_string_next_char(s, &cursor);
        uint32_t c = (uint32_t)cp;
        if ((c >= 0x0590 && c <= 0x05FF) || (c >= 0x0600 && c <= 0x06FF)
            || (c >= 0x0700 && c <= 0x074F) || (c >= 0x0750 && c <= 0x077F)
            || (c >= 0x0780 && c <= 0x07BF) || (c >= 0xFB1D && c <= 0xFDFF)
            || (c >= 0xFE70 && c <= 0xFEFF)) {
            return 1;
        }
    }
    return 0;
}

int64_t velo_string_has_bom(velo_string s) {
    return s.len >= 3 && (unsigned char)s.data[0] == 0xEF
        && (unsigned char)s.data[1] == 0xBB && (unsigned char)s.data[2] == 0xBF;
}

velo_string velo_string_strip_bom(velo_string s) {
    if (velo_string_has_bom(s)) {
        return velo_string_new_copy(s.data + 3, s.len - 3);
    }
    return velo_string_new_copy(s.data, s.len);
}

velo_string velo_string_normalize_newlines(velo_string s) {
    char* out = malloc((size_t)(s.len == 0 ? 1 : s.len));
    if (out == NULL) velo_out_of_memory();
    int64_t at = 0;
    for (int64_t i = 0; i < s.len; i++) {
        if (s.data[i] == '\r') {
            out[at++] = '\n';
            if (i + 1 < s.len && s.data[i + 1] == '\n') {
                i += 1;
            }
        } else {
            out[at++] = s.data[i];
        }
    }
    velo_string result = velo_string_new_copy(out, at);
    free(out);
    return result;
}

typedef struct {
    char* data;
    int64_t len;
} velo_intern_entry;

static velo_intern_entry* g_interned = NULL;
static int64_t g_interned_len = 0;
static int64_t g_interned_cap = 0;

int64_t velo_string_intern(velo_string s) {
    for (int64_t i = 0; i < g_interned_len; i++) {
        if (g_interned[i].len == s.len
            && (s.len == 0 || memcmp(g_interned[i].data, s.data, (size_t)s.len) == 0)) {
            return i;
        }
    }
    if (g_interned_len == g_interned_cap) {
        int64_t next = g_interned_cap == 0 ? 64 : g_interned_cap * 2;
        velo_intern_entry* grown = realloc(g_interned, (size_t)next * sizeof(velo_intern_entry));
        if (grown == NULL) velo_out_of_memory();
        g_interned = grown;
        g_interned_cap = next;
    }
    char* copy = malloc((size_t)(s.len == 0 ? 1 : s.len));
    if (copy == NULL) velo_out_of_memory();
    if (s.len > 0) memcpy(copy, s.data, (size_t)s.len);
    g_interned[g_interned_len].data = copy;
    g_interned[g_interned_len].len = s.len;
    g_interned_len += 1;
    return g_interned_len - 1;
}

velo_string velo_string_intern_lookup(int64_t id) {
    if (id < 0 || id >= g_interned_len) {
        return velo_string_new_copy("", 0);
    }
    return velo_string_new_copy(g_interned[id].data, g_interned[id].len);
}

int64_t velo_string_intern_count(void) {
    return g_interned_len;
}
