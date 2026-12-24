#include "PackageTool/manifest.hpp"
#include <cctype>
#include <sstream>
#include <set>

namespace velo {

ManifestParser::ManifestParser(std::string source, std::string path, DiagnosticEngine &diags)
    : src_(std::move(source)), path_(std::move(path)), diags_(diags) {}

char ManifestParser::peek(size_t o) const { size_t i=pos_+o; return i<src_.size()?src_[i]:'\0'; }
char ManifestParser::get() { if (pos_>=src_.size()) return '\0'; char c=src_[pos_++]; if(c=='\n'){line_++; col_=1;} else col_++; return c; }
bool ManifestParser::eof() const { return pos_>=src_.size(); }
SourceLocation ManifestParser::loc() const { return {path_, line_, col_}; }

void ManifestParser::skipWsComments() {
    for(;;){
        while(!eof() && (peek()==' '||peek()=='\t'||peek()=='\r'||peek()=='\n')) get();
        if (peek()=='/' && peek(1)=='/') { while(!eof() && peek()!='\n') get(); continue; }
        if (peek()=='/' && peek(1)=='*') { get(); get(); while(!eof()){ if(peek()=='*'&&peek(1)=='/'){get();get(); break;} get(); } continue; }
        break;
    }
}

bool ManifestParser::matchChar(char c) { skipWsComments(); if (peek()==c){ get(); return true;} return false; }
void ManifestParser::expectChar(char c, const std::string &msg) { skipWsComments(); if (peek()==c) { get(); return; } diags_.error("E0400", msg, loc()); }

std::string ManifestParser::parseIdent() {
    skipWsComments();
    std::string s;
    if (!(isalpha((unsigned char)peek()) || peek()=='_')) return s;
    while(isalnum((unsigned char)peek()) || peek()=='_') s+=get();
    return s;
}
std::string ManifestParser::parseString() {
    skipWsComments();
    if (peek()!='"') { diags_.error("E0401", "Expected string literal", loc()); return ""; }
    get();
    std::string out;
    while(!eof() && peek()!='"'){
        char c=get();
        if (c=='\\') {
            if (eof()) break;
            char n=get();
            switch(n){ case 'n': out+='\n'; break; case 'r': out+='\r'; break; case 't': out+='\t'; break; case '\\': out+='\\'; break; case '"': out+='"'; break; default: out+=n; break; }
        } else out+=c;
    }
    expectChar('"', "Expected closing quote");
    return out;
}
int64_t ManifestParser::parseInt() {
    skipWsComments();
    std::string s; while(isdigit((unsigned char)peek())) s+=get();
    if (s.empty()) { diags_.error("E0402","Expected integer", loc()); return 0; }
    int64_t v=0; for(char c: s) v=v*10+(c-'0'); return v;
}
bool ManifestParser::parseBool() {
    skipWsComments();
    if (src_.compare(pos_,4,"True")==0) { pos_+=4; col_+=4; return true; }
    if (src_.compare(pos_,5,"False")==0) { pos_+=5; col_+=5; return false; }
    diags_.error("E0403","Expected True or False", loc());
    return false;
}

std::string ManifestParser::parseVersionRef() {
    skipWsComments();
    const auto start = loc();
    std::string s;
    if (peek() == 'v') s += get();
    auto digits = [&] {
        size_t begin = s.size();
        while (isdigit(static_cast<unsigned char>(peek()))) s += get();
        return s.size() != begin;
    };
    bool valid = !s.empty() && digits() && peek() == '.';
    if (valid) {
        s += get();
        valid = digits();
        if (valid && peek() == '.') {
            s += get();
            valid = digits();
        }
    }
    if (!valid) diags_.error("E0404", "Expected a version of the form v1.0 or v1.0.0", start);
    return s;
}

std::optional<Manifest> ManifestParser::parse() {
    Manifest m; m.path = path_;
    skipWsComments();
    // import PackageTool;
    if (parseIdent() != "import") { diags_.error("E0405", "Manifest must start with 'import PackageTool;'", loc()); return std::nullopt; }
    std::string imp = parseIdent();
    if (imp != "PackageTool") { diags_.error("E0405", "Manifest must import PackageTool", loc()); return std::nullopt; }
    expectChar(';', "Expected ';' after import PackageTool");
    skipWsComments();
    if (parseIdent() != "package") { diags_.error("E0406", "Expected 'package' block", loc()); return std::nullopt; }
    expectChar('{', "Expected '{' after package");
    auto nextSetting = [&] {
        skipWsComments();
        if (peek() == ',') { get(); return true; }
        if (peek() != '}') diags_.error("E0400", "Expected ',' or '}' after setting", loc());
        return false;
    };

    auto parseScalar = [&](const std::string &key)->void{
        if (key=="Name") { if(m.hasName) diags_.error("E0407","Duplicate field 'Name'",loc()); m.name=parseString(); m.hasName=true; }
        else if (key=="Description") { if(m.hasDescription) diags_.error("E0407","Duplicate field 'Description'",loc()); m.description=parseString(); m.hasDescription=true; }
        else if (key=="Version") { if(m.hasVersion) diags_.error("E0407","Duplicate field 'Version'",loc()); m.version=parseString(); m.hasVersion=true; }
        else if (key=="EntryPoint") { if(m.hasEntryPoint) diags_.error("E0407","Duplicate field 'EntryPoint'",loc()); m.entryPoint=parseString(); m.hasEntryPoint=true; }
        else if (key=="Type") { if(m.hasType) diags_.error("E0407","Duplicate field 'Type'",loc()); m.type=parseString(); m.hasType=true; }
        else if (key=="Architecture") { if(m.hasArchitecture) diags_.error("E0407","Duplicate field 'Architecture'",loc()); m.architecture=parseString(); m.hasArchitecture=true; }
        else if (key=="PublicModule") { if(m.hasPublicModule) diags_.error("E0407","Duplicate field 'PublicModule'",loc()); m.publicModule=parseString(); m.hasPublicModule=true; }
        else { diags_.error("E0408", "Unknown manifest field '" + key + "'", loc()); // try to consume a value
            skipWsComments();
            if (peek()=='"') parseString(); else if (peek()=='T' || peek()=='F') parseBool(); else if (isdigit((unsigned char)peek())) parseInt(); else parseIdent();
        }
    };

    while (true) {
        skipWsComments();
        if (peek()=='}') { get(); break; }
        if (eof()) { diags_.error("E0409","Unterminated package block", loc()); break; }
        std::string key = parseIdent();
        if (key.empty()) { diags_.error("E0409","Expected field name in manifest", loc()); get(); continue; }
        skipWsComments();
        if (key == "Authors") {
            if (m.hasAuthors) diags_.error("E0407","Duplicate section 'Authors'",loc());
            m.hasAuthors=true;
            expectChar('[', "Expected '[' after Authors");
            skipWsComments();
            if (peek()!=']') {
                m.authors.push_back(parseString());
                while (matchChar(',')) { skipWsComments(); if (peek()==']') break; m.authors.push_back(parseString()); }
            }
            expectChar(']', "Expected ']'");
            expectChar(';', "Expected ';' after Authors section");
        } else if (key == "Platforms") {
            if (m.hasPlatforms) diags_.error("E0407","Duplicate section 'Platforms'",loc());
            m.hasPlatforms=true;
            expectChar('{', "Expected '{' after Platforms");
            skipWsComments();
            if (peek()!='}') {
                while(true) {
                    std::string pname = parseIdent();
                    expectChar('(', "Expected '(' after platform name");
                    std::string ver = parseVersionRef();
                    expectChar(')', "Expected ')' after platform version");
                    m.platforms.push_back({pname, ver});
                    skipWsComments();
                    if (peek()==',') { get(); skipWsComments(); if (peek()=='}') break; continue; }
                    break;
                }
            }
            expectChar('}', "Expected '}'");
            expectChar(';', "Expected ';' after Platforms section");
        } else if (key == "Dependencies" || key == "DevDependencies") {
            bool dev = key=="DevDependencies";
            if (dev ? m.hasDevDependencies : m.hasDependencies) diags_.error("E0407","Duplicate section '"+key+"'",loc());
            if (dev) m.hasDevDependencies=true; else m.hasDependencies=true;
            expectChar('{', "Expected '{'");
            skipWsComments();
            if (peek()!='}') {
                while(true) {
                    ManifestDependency dep;
                    dep.loc = loc();
                    dep.name = parseIdent();
                    skipWsComments();
                    if (peek()=='(') {
                        get();
                        dep.version = parseVersionRef();
                        expectChar(')', "Expected ')'");
                        dep.isLocal = false;
                    } else if (peek()=='{') {
                        get();
                        // local dep: Version: "x", Path: "y"
                        bool hasV=false, hasP=false;
                        while(true) {
                            skipWsComments(); if (peek()=='}' || eof()) break;
                            std::string k = parseIdent();
                            expectChar(':', "Expected ':'");
                            if (k=="Version") { if(hasV) diags_.error("E0407","Duplicate Version in local dependency",loc()); dep.version=parseString(); hasV=true; }
                            else if (k=="Path") { if(hasP) diags_.error("E0407","Duplicate Path in local dependency",loc()); dep.path=parseString(); hasP=true; }
                            else { diags_.error("E0408","Unknown local dependency field '"+k+"'",loc()); if(peek()=='"') parseString(); else parseIdent(); }
                            if (!nextSetting()) break;
                        }
                        expectChar('}', "Expected '}' after local dependency");
                        dep.isLocal = true;
                        if (!hasV || !hasP) diags_.error("E0410", "Local dependency requires Version and Path", dep.loc);
                    } else {
                        diags_.error("E0411", "Expected dependency version or local dependency block", loc());
                    }
                    if (dev) m.devDependencies.push_back(dep); else m.dependencies.push_back(dep);
                    skipWsComments();
                    if (peek()==',') { get(); skipWsComments(); if (peek()=='}') break; continue; }
                    break;
                }
            }
            expectChar('}', "Expected '}'");
            expectChar(';', "Expected ';' after dependencies section");
        } else if (key == "Build") {
            if (m.hasBuild) diags_.error("E0407","Duplicate section 'Build'",loc());
            m.hasBuild=true;
            expectChar('{', "Expected '{'");
            while(true) {
                skipWsComments(); if (peek()=='}' || eof()) break;
                std::string k = parseIdent(); expectChar(':',"Expected ':'");
                if (k=="Optimization") { if(m.build.hasOptimization) diags_.error("E0407","Duplicate Build.Optimization",loc()); m.build.optimization=parseString(); m.build.hasOptimization=true; }
                else if (k=="OutputDirectory") { if(m.build.hasOutputDirectory) diags_.error("E0407","Duplicate Build.OutputDirectory",loc()); m.build.outputDirectory=parseString(); m.build.hasOutputDirectory=true; }
                else if (k=="IntermediateDirectory") { if(m.build.hasIntermediateDirectory) diags_.error("E0407","Duplicate Build.IntermediateDirectory",loc()); m.build.intermediateDirectory=parseString(); m.build.hasIntermediateDirectory=true; }
                else if (k=="Warnings") { if(m.build.hasWarnings) diags_.error("E0407","Duplicate Build.Warnings",loc()); m.build.warnings=parseString(); m.build.hasWarnings=true; }
                else if (k=="TreatWarningsAsErrors") { if(m.build.hasTreatWarningsAsErrors) diags_.error("E0407","Duplicate Build.TreatWarningsAsErrors",loc()); m.build.treatWarningsAsErrors=parseBool(); m.build.hasTreatWarningsAsErrors=true; }
                else { diags_.error("E0408","Unknown Build field '"+k+"'",loc()); if(peek()=='"') parseString(); else if(peek()=='T'||peek()=='F') parseBool(); else parseIdent(); }
                if (!nextSetting()) break;
            }
            expectChar('}', "Expected '}' after Build settings");
            expectChar(';', "Expected ';' after Build section");
        } else if (key == "Tests") {
            if (m.hasTests) diags_.error("E0407","Duplicate section 'Tests'",loc());
            m.hasTests=true;
            expectChar('{', "Expected '{'");
            while(true) {
                skipWsComments(); if (peek()=='}' || eof()) break;
                std::string k = parseIdent(); expectChar(':',"Expected ':'");
                if (k=="Directory") { if(m.tests.hasDirectory) diags_.error("E0407","Duplicate Tests.Directory",loc()); m.tests.directory=parseString(); m.tests.hasDirectory=true; }
                else if (k=="Enabled") { if(m.tests.hasEnabled) diags_.error("E0407","Duplicate Tests.Enabled",loc()); m.tests.enabled=parseBool(); m.tests.hasEnabled=true; }
                else { diags_.error("E0408","Unknown Tests field '"+k+"'",loc()); if(peek()=='"') parseString(); else if(peek()=='T'||peek()=='F') parseBool(); else parseIdent(); }
                if (!nextSetting()) break;
            }
            expectChar('}', "Expected '}' after Tests settings");
            expectChar(';', "Expected ';' after Tests section");
        } else {
            // scalar
            expectChar(':', "Expected ':' after field name");
            parseScalar(key);
            nextSetting();
        }
    }
    expectChar(';', "Expected ';' after package block");
    skipWsComments();
    if (!eof()) diags_.error("E0409", "Unexpected content after package block", loc());
    return m;
}

bool validateManifest(const Manifest &m, DiagnosticEngine &diags) {
    bool ok = true;
    auto err=[&](const std::string& msg){ diags.error("E0412", msg, {m.path,1,1}); ok=false; };
    if (!m.hasName) err("Manifest is missing required field 'Name'");
    if (!m.hasVersion) err("Manifest is missing required field 'Version'");
    if (!m.hasType) err("Manifest is missing required field 'Type'");
    if (!m.hasPlatforms) err("Manifest is missing required section 'Platforms'");
    if (m.type != "Console" && m.type != "Library" && m.type != "Application" && m.type != "Component") {
        if (m.hasType) err("Unknown project type '" + m.type + "'");
    }
    if (m.type == "Console") {
        if (!m.hasEntryPoint) err("Console project requires 'EntryPoint'");
        else if (m.entryPoint != "Sources/Main.vl") err("Console EntryPoint must be 'Sources/Main.vl'");
        if (m.hasPublicModule) err("Console project must not declare 'PublicModule'");
    }
    if (m.type == "Library") {
        if (!m.hasPublicModule) err("Library project requires 'PublicModule'");
        if (m.hasEntryPoint) err("Library project must not declare 'EntryPoint'");
    }
    if (m.type == "Application") {
        err("Project type '" + m.type + "' is reserved for a future version");
    }
    if (m.type == "Component") err("Project type 'Component' was removed from Velo; it belongs to Kodiak");
    if (m.hasArchitecture && m.architecture != "X86_64") err("Unsupported architecture '" + m.architecture + "' (only X86_64 is supported)");
    for (auto &p : m.platforms) {
        if (p.name != "Linux" && p.name != "XoraOS") err("Unknown platform '" + p.name + "'");
    }
    if (m.platforms.empty() && m.hasPlatforms) err("Platforms section must declare at least one platform");
    if (m.build.optimization != "Debug" && m.build.optimization != "Release") err("Build.Optimization must be 'Debug' or 'Release'");
    if (m.build.warnings != "All" && m.build.warnings != "Normal" && m.build.warnings != "None") err("Build.Warnings must be 'All', 'Normal', or 'None'");
    // duplicate dep names
    std::set<std::string> seen;
    for (auto &d : m.dependencies) { if(!seen.insert("d:"+d.name).second) err("Duplicate dependency '" + d.name + "'"); }
    for (auto &d : m.devDependencies) { if(!seen.insert("dd:"+d.name).second) err("Duplicate dev dependency '" + d.name + "'"); }
    return ok;
}

} // namespace velo
