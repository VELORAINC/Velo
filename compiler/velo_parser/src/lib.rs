use thiserror::Error;
use velo_ast::*;
use velo_lexer::{Lexer, Token, TokenKind};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("[line {line}, col {col}] {message}")]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

struct ModuleParts {
    name: String,
    imports: Vec<Import>,
    aliases: Vec<Alias>,
    structs: Vec<StructDecl>,
    enums: Vec<EnumDecl>,
    classes: Vec<ClassDecl>,
    protocols: Vec<ProtocolDecl>,
    extensions: Vec<ExtensionDecl>,
    extern_functions: Vec<ExternFn>,
    functions: Vec<Function>,
    private_items: Vec<String>,
}

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    extra_structs: Vec<StructDecl>,
    extra_enums: Vec<EnumDecl>,
    extra_classes: Vec<ClassDecl>,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            pos: 0,
            extra_structs: Vec::new(),
            extra_enums: Vec::new(),
            extra_classes: Vec::new(),
        }
    }

    pub fn parse_program(mut self) -> Result<Program, ParseError> {
        let mut imports = Vec::new();
        let mut aliases = Vec::new();
        let mut structs = Vec::new();
        let mut enums = Vec::new();
        let mut classes = Vec::new();
        let mut protocols = Vec::new();
        let mut extensions = Vec::new();
        let mut extern_functions = Vec::new();
        let mut functions = Vec::new();
        let mut modules = Vec::new();
        let mut private_items = Vec::new();
        while !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            if self.check(&TokenKind::Module) {
                let parts = self.parse_module()?;
                modules.push(parts.name);
                private_items.extend(parts.private_items);
                imports.extend(parts.imports);
                aliases.extend(parts.aliases);
                structs.extend(parts.structs);
                enums.extend(parts.enums);
                classes.extend(parts.classes);
                protocols.extend(parts.protocols);
                extensions.extend(parts.extensions);
                extern_functions.extend(parts.extern_functions);
                functions.extend(parts.functions);
            } else if self.check(&TokenKind::Import) {
                imports.push(self.parse_import()?);
            } else if self.check(&TokenKind::Alias) {
                aliases.push(self.parse_alias()?);
            } else if self.check(&TokenKind::Struct) || self.check_c_struct() {
                structs.push(self.parse_struct_with_prefix(None)?);
            } else if self.check(&TokenKind::Enum) {
                enums.push(self.parse_enum_with_prefix(None)?);
            } else if self.check(&TokenKind::Class) {
                classes.push(self.parse_class_with_prefix(None)?);
            } else if self.check(&TokenKind::Protocol) {
                protocols.push(self.parse_protocol()?);
            } else if self.check(&TokenKind::Extension) {
                extensions.push(self.parse_extension()?);
            } else if self.check(&TokenKind::Extern) {
                extern_functions.push(self.parse_extern_fn()?);
            } else if self.check(&TokenKind::At) {
                functions.push(self.parse_attributed_function()?);
            } else if self.check(&TokenKind::TypeAlias) {
                let kw = self.consume(&TokenKind::TypeAlias, "expected 'typealias'")?;
                let name = self.consume_ident("expected typealias name")?;
                self.consume(&TokenKind::Eq, "expected '=' in typealias")?;
                let ty = self.parse_type()?;
                self.consume(&TokenKind::Semicolon, "expected ';' after typealias")?;
                aliases.push(Alias {
                    name: name.lexeme.clone(),
                    ty,
                    span: span_of(&kw),
                });
            } else {
                functions.push(self.parse_function()?);
            }
        }
        structs.extend(self.extra_structs);
        enums.extend(self.extra_enums);
        classes.extend(self.extra_classes);
        Ok(Program {
            imports,
            modules,
            private_items,
            aliases,
            structs,
            enums,
            classes,
            protocols,
            extensions,
            extern_functions,
            functions,
        })
    }

    fn parse_module(&mut self) -> Result<ModuleParts, ParseError> {
        self.consume(&TokenKind::Module, "expected 'module'")?;
        let name = self.consume_ident("expected module name")?;
        let module = name.lexeme.clone();
        self.consume(&TokenKind::LBrace, "expected '{' after module name")?;
        let mut parts = ModuleParts {
            name: module.clone(),
            imports: Vec::new(),
            aliases: Vec::new(),
            structs: Vec::new(),
            enums: Vec::new(),
            classes: Vec::new(),
            protocols: Vec::new(),
            extensions: Vec::new(),
            extern_functions: Vec::new(),
            functions: Vec::new(),
            private_items: Vec::new(),
        };
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            let mut is_private = false;
            if self.match_kind(&TokenKind::Public) {
            } else if self.match_kind(&TokenKind::Private) {
                is_private = true;
            }
            let mut qualified = String::new();
            if self.check(&TokenKind::Import) {
                let mut import = self.parse_import()?;
                import.module = Some(module.clone());
                parts.imports.push(import);
            } else if self.check(&TokenKind::Alias) {
                let mut alias = self.parse_alias()?;
                qualified = format!("{}.{}", module, alias.name);
                alias.name = qualified.clone();
                parts.aliases.push(alias);
            } else if self.check(&TokenKind::TypeAlias) {
                let mut alias = self.parse_typealias()?;
                qualified = format!("{}.{}", module, alias.name);
                alias.name = qualified.clone();
                parts.aliases.push(alias);
            } else if self.check(&TokenKind::Struct) || self.check_c_struct() {
                let mut item = self.parse_struct_with_prefix(Some(module.clone()))?;
                qualified = item.name.clone();
                item.name = qualified.clone();
                parts.structs.push(item);
            } else if self.check(&TokenKind::Enum) {
                let mut item = self.parse_enum_with_prefix(Some(module.clone()))?;
                qualified = item.name.clone();
                item.name = qualified.clone();
                parts.enums.push(item);
            } else if self.check(&TokenKind::Class) {
                let mut item = self.parse_class_with_prefix(Some(module.clone()))?;
                qualified = item.name.clone();
                item.name = qualified.clone();
                parts.classes.push(item);
            } else if self.check(&TokenKind::Protocol) {
                let mut item = self.parse_protocol()?;
                qualified = format!("{}.{}", module, item.name);
                item.name = qualified.clone();
                parts.protocols.push(item);
            } else if self.check(&TokenKind::Extension) {
                parts.extensions.push(self.parse_extension()?);
            } else if self.check(&TokenKind::Extern) {
                let mut item = self.parse_extern_fn()?;
                qualified = format!("{}.{}", module, item.name);
                item.name = qualified.clone();
                parts.extern_functions.push(item);
            } else if self.check(&TokenKind::At) {
                let item = self.parse_attributed_function()?;
                qualified = item.name.clone();
                parts.functions.push(item);
            } else {
                let mut item = self.parse_function()?;
                qualified = format!("{}.{}", module, item.name);
                item.name = qualified.clone();
                parts.functions.push(item);
            }
            if is_private && !qualified.is_empty() {
                parts.private_items.push(qualified);
            }
        }
        self.consume(&TokenKind::RBrace, "expected '}' after module body")?;
        self.match_kind(&TokenKind::Semicolon);
        Ok(parts)
    }

    /// Parse a whole program, recovering at top-level declaration boundaries.
    pub fn parse_program_recover(mut self) -> (Program, Vec<ParseError>) {
        let mut imports = Vec::new();
        let mut aliases = Vec::new();
        let mut structs = Vec::new();
        let mut enums = Vec::new();
        let mut classes = Vec::new();
        let mut protocols = Vec::new();
        let mut extensions = Vec::new();
        let mut extern_functions = Vec::new();
        let mut functions = Vec::new();
        let mut modules = Vec::new();
        let mut private_items = Vec::new();
        let mut diagnostics = Vec::new();

        while !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            let before = self.pos;
            let result: Result<(), ParseError> = if self.check(&TokenKind::Module) {
                self.parse_module().map(|parts| {
                    modules.push(parts.name);
                    private_items.extend(parts.private_items);
                    imports.extend(parts.imports);
                    aliases.extend(parts.aliases);
                    structs.extend(parts.structs);
                    enums.extend(parts.enums);
                    classes.extend(parts.classes);
                    protocols.extend(parts.protocols);
                    extensions.extend(parts.extensions);
                    extern_functions.extend(parts.extern_functions);
                    functions.extend(parts.functions);
                })
            } else if self.check(&TokenKind::Import) {
                self.parse_import().map(|v| imports.push(v))
            } else if self.check(&TokenKind::Alias) {
                self.parse_alias().map(|v| aliases.push(v))
            } else if self.check(&TokenKind::TypeAlias) {
                self.parse_typealias().map(|v| aliases.push(v))
            } else if self.check(&TokenKind::Struct) || self.check_c_struct() {
                self.parse_struct_with_prefix(None).map(|v| structs.push(v))
            } else if self.check(&TokenKind::Enum) {
                self.parse_enum_with_prefix(None).map(|v| enums.push(v))
            } else if self.check(&TokenKind::Class) {
                self.parse_class_with_prefix(None).map(|v| classes.push(v))
            } else if self.check(&TokenKind::Protocol) {
                self.parse_protocol().map(|v| protocols.push(v))
            } else if self.check(&TokenKind::Extension) {
                self.parse_extension().map(|v| extensions.push(v))
            } else if self.check(&TokenKind::Extern) {
                self.parse_extern_fn().map(|v| extern_functions.push(v))
            } else if self.check(&TokenKind::At) {
                self.parse_attributed_function().map(|v| functions.push(v))
            } else {
                self.parse_function().map(|v| functions.push(v))
            };
            if let Err(e) = result {
                diagnostics.push(e);
                if self.pos == before {
                    self.advance();
                }
                while !self.check(&TokenKind::Eof)
                    && !matches!(
                        self.peek().kind,
                        TokenKind::Fn
                            | TokenKind::Struct
                            | TokenKind::Enum
                            | TokenKind::Class
                            | TokenKind::Protocol
                            | TokenKind::Extension
                            | TokenKind::Alias
                            | TokenKind::TypeAlias
                            | TokenKind::Import
                            | TokenKind::Extern
                            | TokenKind::At
                    )
                {
                    self.advance();
                }
            }
        }
        structs.extend(self.extra_structs);
        enums.extend(self.extra_enums);
        classes.extend(self.extra_classes);
        (
            Program {
                imports,
                modules,
                private_items,
                aliases,
                structs,
                enums,
                classes,
                protocols,
                extensions,
                extern_functions,
                functions,
            },
            diagnostics,
        )
    }

    /// Parse a single expression. Used for string interpolation fragments.
    pub fn parse_expression_only(mut self) -> Result<Expr, ParseError> {
        let expr = self.parse_expression()?;
        if !self.check(&TokenKind::Eof) {
            return Err(self.err_here("unexpected token in expression"));
        }
        Ok(expr)
    }

    fn parse_import(&mut self) -> Result<Import, ParseError> {
        let kw = self.consume(&TokenKind::Import, "expected 'import'")?;
        if self.check(&TokenKind::String) {
            let path = self.advance().clone();
            self.consume(&TokenKind::Semicolon, "expected ';' after import")?;
            return Ok(Import {
                path: path.lexeme.clone(),
                span: span_of(&kw),
                module: None,
            });
        }
        let mut name = self.consume_ident("expected a file path or module name after 'import'")?.lexeme.clone();
        while self.match_kind(&TokenKind::Dot) {
            let part = self.consume_ident("expected a name after '.' in import")?;
            name.push('.');
            name.push_str(&part.lexeme);
        }
        self.consume(&TokenKind::Semicolon, "expected ';' after import")?;
        Ok(Import {
            path: format!("module:{}", name),
            span: span_of(&kw),
            module: None,
        })
    }

    fn parse_generic_params(&mut self) -> Result<Vec<GenericParam>, ParseError> {
        let mut params = Vec::new();
        if !self.match_kind(&TokenKind::Lt) {
            return Ok(params);
        }
        if self.check(&TokenKind::Gt) {
            self.advance();
            return Ok(params);
        }
        loop {
            let name = self.consume_ident("expected generic parameter name")?;
            let mut constraints = Vec::new();
            if self.match_kind(&TokenKind::Colon) {
                loop {
                    let mut constraint = self
                        .consume_ident("expected protocol constraint")?
                        .lexeme
                        .clone();
                    while self.match_kind(&TokenKind::Dot) {
                        let part = self.consume_ident("expected type name after '.'")?;
                        constraint.push('.');
                        constraint.push_str(&part.lexeme);
                    }
                    constraints.push(constraint);
                    if !self.match_kind(&TokenKind::Amp) {
                        break;
                    }
                }
            }
            params.push(GenericParam {
                name: name.lexeme.clone(),
                constraints,
                span: span_of(&name),
            });
            if !self.match_kind(&TokenKind::Comma) {
                break;
            }
        }
        self.consume(&TokenKind::Gt, "expected '>' after generic parameters")?;
        Ok(params)
    }

    fn parse_type_args(&mut self) -> Result<Vec<Type>, ParseError> {
        let mut args = Vec::new();
        if !self.match_kind(&TokenKind::Lt) {
            return Ok(args);
        }
        if !self.check(&TokenKind::Gt) {
            loop {
                args.push(self.parse_type()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.consume(&TokenKind::Gt, "expected '>' after type arguments")?;
        Ok(args)
    }

    fn parse_type_name(&mut self) -> Result<String, ParseError> {
        let mut name = self.consume_ident("expected type name")?.lexeme.clone();
        while self.match_kind(&TokenKind::Dot) {
            let part = self.consume_ident("expected nested type name after '.'")?;
            name.push('.');
            name.push_str(&part.lexeme);
        }
        Ok(name)
    }

    fn parse_type_names(&mut self) -> Result<Vec<String>, ParseError> {
        let mut names = Vec::new();
        if self.match_kind(&TokenKind::Colon) {
            loop {
                names.push(self.parse_type_name()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        Ok(names)
    }

    fn parse_protocol(&mut self) -> Result<ProtocolDecl, ParseError> {
        let kw = self.consume(&TokenKind::Protocol, "expected 'protocol'")?;
        let name = self.consume_ident("expected protocol name")?;
        let inherits = self.parse_type_names()?;
        self.consume(&TokenKind::LBrace, "expected '{' after protocol name")?;

        let mut associated = Vec::new();
        let mut methods = Vec::new();
        let mut properties = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            if self.check(&TokenKind::AssociatedType) {
                let assoc_kw =
                    self.consume(&TokenKind::AssociatedType, "expected 'associatedtype'")?;
                let assoc_name = self.consume_ident("expected associated type name")?;
                self.consume(&TokenKind::Semicolon, "expected ';' after associatedtype")?;
                associated.push(AssociatedTypeDecl {
                    name: assoc_name.lexeme.clone(),
                    span: span_of(&assoc_kw),
                });
            } else if self.check(&TokenKind::Var) || self.check(&TokenKind::Const) {
                let prop_kw = self.advance().clone();
                let prop_name = self.consume_ident("expected property name")?;
                self.consume(&TokenKind::Colon, "expected ':' after property name")?;
                let ty = self.parse_type()?;
                self.consume(&TokenKind::LBrace, "expected '{' after property type")?;
                let get_tok = self.consume_ident("expected 'get' in property requirement")?;
                if get_tok.lexeme != "get" {
                    return Err(ParseError {
                        message: "expected 'get' in property requirement".into(),
                        line: get_tok.line,
                        col: get_tok.col,
                    });
                }
                let settable = self.check(&TokenKind::Ident) && self.peek().lexeme == "set";
                if settable {
                    self.advance();
                }
                self.consume(
                    &TokenKind::RBrace,
                    "expected '}' after property requirement",
                )?;
                self.consume(
                    &TokenKind::Semicolon,
                    "expected ';' after property requirement",
                )?;
                properties.push(PropertyReq {
                    name: prop_name.lexeme.clone(),
                    ty,
                    settable,
                    span: span_of(&prop_kw),
                });
            } else if self.check(&TokenKind::Fn) || self.check(&TokenKind::Mutating) {
                self.match_kind(&TokenKind::Mutating);
                let fn_tok = self.consume(&TokenKind::Fn, "expected 'fn'")?;
                let method_name = self.consume_ident("expected method name")?;
                self.consume(&TokenKind::LParen, "expected '(' after method name")?;
                let params = self.parse_params_until_rparen()?;
                let return_type = if self.match_kind(&TokenKind::FatArrow) {
                    self.parse_type()?
                } else {
                    Type::Void
                };
                self.consume(&TokenKind::Semicolon, "expected ';' after protocol method")?;
                methods.push(ProtocolMethodDecl {
                    name: method_name.lexeme.clone(),
                    params,
                    return_type,
                    span: span_of(&fn_tok),
                });
            } else {
                return Err(self.err_here(
                    "expected 'associatedtype', a property requirement, or a method requirement",
                ));
            }
        }
        self.consume(&TokenKind::RBrace, "expected '}' after protocol body")?;
        Ok(ProtocolDecl {
            name: name.lexeme.clone(),
            inherits,
            associated,
            methods,
            properties,
            span: span_of(&kw),
        })
    }

    fn parse_extension(&mut self) -> Result<ExtensionDecl, ParseError> {
        let kw = self.consume(&TokenKind::Extension, "expected 'extension'")?;
        let target = self.parse_type_name()?;
        let conformances = self.parse_type_names()?;
        self.consume(&TokenKind::LBrace, "expected '{' after extension target")?;

        let mut methods = Vec::new();
        let mut init = None;
        let mut subscript = None;
        let mut type_aliases = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            if self.check(&TokenKind::TypeAlias) {
                let alias_kw = self.consume(&TokenKind::TypeAlias, "expected 'typealias'")?;
                let alias_name = self.consume_ident("expected typealias name")?;
                self.consume(&TokenKind::Eq, "expected '=' in typealias")?;
                let ty = self.parse_type()?;
                self.consume(&TokenKind::Semicolon, "expected ';' after typealias")?;
                type_aliases.push(AssociatedTypeAlias {
                    name: alias_name.lexeme.clone(),
                    ty,
                    span: span_of(&alias_kw),
                });
            } else if self.check(&TokenKind::Fn) || self.check(&TokenKind::Mutating) {
                let mutating = self.match_kind(&TokenKind::Mutating);
                let fn_tok = self.consume(&TokenKind::Fn, "expected 'fn'")?;
                methods.push(self.parse_method(fn_tok, mutating, false)?);
            } else if self.check(&TokenKind::Init) {
                let init_tok = self.consume(&TokenKind::Init, "expected 'init'")?;
                if init.is_some() {
                    return Err(ParseError {
                        message: "an extension can have only one 'init'".into(),
                        line: init_tok.line,
                        col: init_tok.col,
                    });
                }
                self.consume(&TokenKind::LParen, "expected '(' after 'init'")?;
                let params = self.parse_params_until_rparen()?;
                let body = self.parse_block()?;
                init = Some(InitDecl {
                    params,
                    body,
                    span: span_of(&init_tok),
                });
            } else if self.check(&TokenKind::Subscript) {
                if subscript.is_some() {
                    return Err(self.err_here("an extension can have only one subscript"));
                }
                subscript = Some(self.parse_subscript()?);
            } else {
                return Err(self.err_here(
                    "expected a method, 'init', subscript, or typealias in extension body",
                ));
            }
        }
        self.consume(&TokenKind::RBrace, "expected '}' after extension body")?;
        Ok(ExtensionDecl {
            target,
            conformances,
            methods,
            init,
            subscript,
            type_aliases,
            span: span_of(&kw),
        })
    }

    fn parse_struct(&mut self) -> Result<StructDecl, ParseError> {
        self.parse_struct_with_prefix(None)
    }

    fn check_c_struct(&self) -> bool {
        self.check(&TokenKind::At)
            && self.tokens.get(self.pos + 1).is_some_and(|token| token.lexeme == "c_struct")
    }

    fn parse_struct_with_prefix(
        &mut self,
        prefix: Option<String>,
    ) -> Result<StructDecl, ParseError> {
        let c_layout = self.check_c_struct();
        if c_layout {
            self.advance();
            self.advance();
        }
        let kw = self.consume(&TokenKind::Struct, "expected 'struct'")?;
        let name_tok = self.consume_ident("expected struct name")?;
        let name = match prefix {
            Some(prefix) => format!("{}.{}", prefix, name_tok.lexeme),
            None => name_tok.lexeme.clone(),
        };
        let generic_params = self.parse_generic_params()?;
        if c_layout && !generic_params.is_empty() {
            return Err(self.err_at(&name_tok, "'@c_struct' cannot have generic parameters"));
        }
        let conformances = self.parse_type_names()?;
        self.consume(&TokenKind::LBrace, "expected '{' after struct name")?;

        let mut type_aliases = Vec::new();
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        let mut init = None;
        let mut subscript = None;
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            if self.check(&TokenKind::TypeAlias) {
                let alias_kw = self.consume(&TokenKind::TypeAlias, "expected 'typealias'")?;
                let alias_name = self.consume_ident("expected typealias name")?;
                self.consume(&TokenKind::Eq, "expected '=' in typealias")?;
                let ty = self.parse_type()?;
                self.consume(&TokenKind::Semicolon, "expected ';' after typealias")?;
                type_aliases.push(AssociatedTypeAlias {
                    name: alias_name.lexeme.clone(),
                    ty,
                    span: span_of(&alias_kw),
                });
            } else if self.check(&TokenKind::Struct) || self.check_c_struct() {
                let nested = self.parse_struct_with_prefix(Some(name.clone()))?;
                self.extra_structs.push(nested);
            } else if self.check(&TokenKind::Enum) {
                let nested = self.parse_enum_with_prefix(Some(name.clone()))?;
                self.extra_enums.push(nested);
            } else if self.check(&TokenKind::Class) {
                let nested = self.parse_class_with_prefix(Some(name.clone()))?;
                self.extra_classes.push(nested);
            } else if self.check(&TokenKind::Subscript) {
                if subscript.is_some() {
                    return Err(self.err_here("a type can have only one subscript"));
                }
                subscript = Some(self.parse_subscript()?);
            } else if self.check(&TokenKind::Var)
                || self.check(&TokenKind::Const)
                || self.check(&TokenKind::Weak)
                || self.check(&TokenKind::Unowned)
            {
                let storage = self.parse_storage();
                let mutable = self.check(&TokenKind::Var);
                let field_kw = self.advance().clone();
                let field_name = self.consume_ident("expected field name")?;
                self.consume(&TokenKind::Colon, "expected ':' after field name")?;
                let ty = self.parse_type()?;
                self.consume(
                    &TokenKind::Semicolon,
                    "expected ';' after field declaration",
                )?;
                fields.push(FieldDecl {
                    name: field_name.lexeme.clone(),
                    ty,
                    mutable,
                    storage,
                    span: span_of(&field_kw),
                });
            } else if self.check(&TokenKind::Mutating) || self.check(&TokenKind::Fn) {
                let mutating = self.match_kind(&TokenKind::Mutating);
                let fn_tok = self.consume(&TokenKind::Fn, "expected 'fn' after 'mutating'")?;
                methods.push(self.parse_method(fn_tok, mutating, false)?);
            } else if self.check(&TokenKind::Init) {
                let init_tok = self.consume(&TokenKind::Init, "expected 'init'")?;
                if init.is_some() {
                    return Err(ParseError {
                        message: "a struct can have only one 'init'".into(),
                        line: init_tok.line,
                        col: init_tok.col,
                    });
                }
                self.consume(&TokenKind::LParen, "expected '(' after 'init'")?;
                let params = self.parse_params_until_rparen()?;
                let body = self.parse_block()?;
                init = Some(InitDecl {
                    params,
                    body,
                    span: span_of(&init_tok),
                });
            } else {
                return Err(self.err_here("expected a field, method, or 'init' in struct body"));
            }
        }
        self.consume(&TokenKind::RBrace, "expected '}' after struct body")?;
        if c_layout && fields.is_empty() {
            return Err(self.err_at(&name_tok, "'@c_struct' requires at least one field"));
        }
        Ok(StructDecl {
            name,
            c_layout,
            generic_params,
            conformances,
            type_aliases,
            fields,
            methods,
            init,
            subscript,
            span: span_of(&kw),
        })
    }

    fn parse_subscript(&mut self) -> Result<SubscriptDecl, ParseError> {
        let kw = self.consume(&TokenKind::Subscript, "expected 'subscript'")?;
        self.consume(&TokenKind::LParen, "expected '(' after 'subscript'")?;
        let param = self.parse_param()?;
        self.consume(&TokenKind::RParen, "expected ')' after subscript parameter")?;
        self.consume(
            &TokenKind::FatArrow,
            "expected '=>' after subscript parameter",
        )?;
        let return_type = self.parse_type()?;
        self.consume(
            &TokenKind::LBrace,
            "expected '{' after subscript return type",
        )?;

        let get_tok = self.consume_ident("expected 'get' in subscript")?;
        if get_tok.lexeme != "get" {
            return Err(ParseError {
                message: "expected 'get' in subscript".into(),
                line: get_tok.line,
                col: get_tok.col,
            });
        }
        let get_body = self.parse_block()?;
        let set_body = if self.check(&TokenKind::Ident) && self.peek().lexeme == "set" {
            self.advance();
            Some(self.parse_block()?)
        } else {
            None
        };
        self.consume(&TokenKind::RBrace, "expected '}' after subscript")?;
        Ok(SubscriptDecl {
            param,
            return_type,
            get_body,
            set_body,
            span: span_of(&kw),
        })
    }

    fn parse_enum(&mut self) -> Result<EnumDecl, ParseError> {
        self.parse_enum_with_prefix(None)
    }

    fn parse_enum_with_prefix(&mut self, prefix: Option<String>) -> Result<EnumDecl, ParseError> {
        let kw = self.consume(&TokenKind::Enum, "expected 'enum'")?;
        let name_tok = self.consume_ident("expected enum name")?;
        let name = match prefix {
            Some(prefix) => format!("{}.{}", prefix, name_tok.lexeme),
            None => name_tok.lexeme.clone(),
        };
        let generic_params = self.parse_generic_params()?;
        let conformances = self.parse_type_names()?;
        self.consume(&TokenKind::LBrace, "expected '{' after enum name")?;

        let mut type_aliases = Vec::new();
        let mut cases = Vec::new();
        let mut methods = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            if self.check(&TokenKind::TypeAlias) {
                let alias_kw = self.consume(&TokenKind::TypeAlias, "expected 'typealias'")?;
                let alias_name = self.consume_ident("expected typealias name")?;
                self.consume(&TokenKind::Eq, "expected '=' in typealias")?;
                let ty = self.parse_type()?;
                self.consume(&TokenKind::Semicolon, "expected ';' after typealias")?;
                type_aliases.push(AssociatedTypeAlias {
                    name: alias_name.lexeme.clone(),
                    ty,
                    span: span_of(&alias_kw),
                });
            } else if self.check(&TokenKind::Struct) || self.check_c_struct() {
                let nested = self.parse_struct_with_prefix(Some(name.clone()))?;
                self.extra_structs.push(nested);
            } else if self.check(&TokenKind::Enum) {
                let nested = self.parse_enum_with_prefix(Some(name.clone()))?;
                self.extra_enums.push(nested);
            } else if self.check(&TokenKind::Class) {
                let nested = self.parse_class_with_prefix(Some(name.clone()))?;
                self.extra_classes.push(nested);
            } else if self.check(&TokenKind::Case) {
                let case_kw = self.consume(&TokenKind::Case, "expected 'case'")?;
                let case_name = self.consume_ident("expected case name")?;
                let mut associated = Vec::new();
                if self.match_kind(&TokenKind::LParen) {
                    if !self.check(&TokenKind::RParen) {
                        loop {
                            associated.push(self.parse_type()?);
                            if !self.match_kind(&TokenKind::Comma) {
                                break;
                            }
                            if self.check(&TokenKind::RParen) {
                                break;
                            }
                        }
                    }
                    self.consume(&TokenKind::RParen, "expected ')' after case types")?;
                }
                self.consume(&TokenKind::Semicolon, "expected ';' after enum case")?;
                cases.push(EnumCaseDecl {
                    name: case_name.lexeme.clone(),
                    associated,
                    span: span_of(&case_kw),
                });
            } else if self.check(&TokenKind::Fn) || self.check(&TokenKind::Mutating) {
                let mutating = self.match_kind(&TokenKind::Mutating);
                let fn_tok = self.consume(&TokenKind::Fn, "expected 'fn'")?;
                methods.push(self.parse_method(fn_tok, mutating, false)?);
            } else {
                return Err(self.err_here("expected 'case' or a method in enum body"));
            }
        }
        self.consume(&TokenKind::RBrace, "expected '}' after enum body")?;
        Ok(EnumDecl {
            name,
            generic_params,
            conformances,
            type_aliases,
            cases,
            methods,
            span: span_of(&kw),
        })
    }

    fn parse_class(&mut self) -> Result<ClassDecl, ParseError> {
        self.parse_class_with_prefix(None)
    }

    fn parse_class_with_prefix(&mut self, prefix: Option<String>) -> Result<ClassDecl, ParseError> {
        let kw = self.consume(&TokenKind::Class, "expected 'class'")?;
        let name_tok = self.consume_ident("expected class name")?;
        let name = match prefix {
            Some(prefix) => format!("{}.{}", prefix, name_tok.lexeme),
            None => name_tok.lexeme.clone(),
        };
        let generic_params = self.parse_generic_params()?;
        let inherits = self.parse_type_names()?;
        self.consume(&TokenKind::LBrace, "expected '{' after class name")?;

        let mut type_aliases = Vec::new();
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        let mut init = None;
        let mut deinit = None;
        let mut subscript = None;
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            if self.check(&TokenKind::TypeAlias) {
                let alias_kw = self.consume(&TokenKind::TypeAlias, "expected 'typealias'")?;
                let alias_name = self.consume_ident("expected typealias name")?;
                self.consume(&TokenKind::Eq, "expected '=' in typealias")?;
                let ty = self.parse_type()?;
                self.consume(&TokenKind::Semicolon, "expected ';' after typealias")?;
                type_aliases.push(AssociatedTypeAlias {
                    name: alias_name.lexeme.clone(),
                    ty,
                    span: span_of(&alias_kw),
                });
            } else if self.check(&TokenKind::Struct) || self.check_c_struct() {
                let nested = self.parse_struct_with_prefix(Some(name.clone()))?;
                self.extra_structs.push(nested);
            } else if self.check(&TokenKind::Enum) {
                let nested = self.parse_enum_with_prefix(Some(name.clone()))?;
                self.extra_enums.push(nested);
            } else if self.check(&TokenKind::Class) {
                let nested = self.parse_class_with_prefix(Some(name.clone()))?;
                self.extra_classes.push(nested);
            } else if self.check(&TokenKind::Subscript) {
                if subscript.is_some() {
                    return Err(self.err_here("a type can have only one subscript"));
                }
                subscript = Some(self.parse_subscript()?);
            } else if self.check(&TokenKind::Var)
                || self.check(&TokenKind::Const)
                || self.check(&TokenKind::Weak)
                || self.check(&TokenKind::Unowned)
            {
                let storage = self.parse_storage();
                let mutable = self.check(&TokenKind::Var);
                let field_kw = self.advance().clone();
                let field_name = self.consume_ident("expected field name")?;
                self.consume(&TokenKind::Colon, "expected ':' after field name")?;
                let ty = self.parse_type()?;
                self.consume(
                    &TokenKind::Semicolon,
                    "expected ';' after field declaration",
                )?;
                fields.push(FieldDecl {
                    name: field_name.lexeme.clone(),
                    ty,
                    mutable,
                    storage,
                    span: span_of(&field_kw),
                });
            } else if self.check(&TokenKind::Override) {
                self.advance();
                let fn_tok = self.consume(&TokenKind::Fn, "expected 'fn' after 'override'")?;
                methods.push(self.parse_method(fn_tok, false, true)?);
            } else if self.check(&TokenKind::Fn) {
                let fn_tok = self.consume(&TokenKind::Fn, "expected 'fn'")?;
                methods.push(self.parse_method(fn_tok, false, false)?);
            } else if self.check(&TokenKind::Init) {
                let init_tok = self.consume(&TokenKind::Init, "expected 'init'")?;
                if init.is_some() {
                    return Err(ParseError {
                        message: "a class can have only one 'init'".into(),
                        line: init_tok.line,
                        col: init_tok.col,
                    });
                }
                self.consume(&TokenKind::LParen, "expected '(' after 'init'")?;
                let params = self.parse_params_until_rparen()?;
                let body = self.parse_block()?;
                init = Some(InitDecl {
                    params,
                    body,
                    span: span_of(&init_tok),
                });
            } else if self.check(&TokenKind::Deinit) {
                let deinit_tok = self.consume(&TokenKind::Deinit, "expected 'deinit'")?;
                let body = self.parse_block()?;
                deinit = Some(DeinitDecl {
                    body,
                    span: span_of(&deinit_tok),
                });
            } else {
                return Err(
                    self.err_here("expected a field, method, 'init', or 'deinit' in class body")
                );
            }
        }
        self.consume(&TokenKind::RBrace, "expected '}' after class body")?;
        Ok(ClassDecl {
            name,
            generic_params,
            inherits,
            type_aliases,
            fields,
            methods,
            init,
            deinit,
            subscript,
            span: span_of(&kw),
        })
    }

    fn parse_method(
        &mut self,
        fn_tok: Token,
        mutating: bool,
        is_override: bool,
    ) -> Result<MethodDecl, ParseError> {
        let name = self.consume_ident("expected method name")?;
        let generic_params = self.parse_generic_params()?;
        self.consume(&TokenKind::LParen, "expected '(' after method name")?;
        let params = self.parse_params_until_rparen()?;
        let return_type = if self.match_kind(&TokenKind::FatArrow) {
            self.parse_type()?
        } else {
            Type::Void
        };
        let body = self.parse_block()?;
        Ok(MethodDecl {
            name: name.lexeme.clone(),
            generic_params,
            params,
            return_type,
            body,
            mutating,
            is_override,
            span: span_of(&fn_tok),
        })
    }

    fn parse_params_until_rparen(&mut self) -> Result<Vec<Param>, ParseError> {
        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                params.push(self.parse_param()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }
        self.consume(&TokenKind::RParen, "expected ')' after parameters")?;
        let variadic_count = params.iter().filter(|p| p.variadic).count();
        if variadic_count > 1 {
            return Err(self.err_here("a function can have at most one variadic parameter"));
        }
        if let Some(pos) = params.iter().position(|p| p.variadic) {
            if pos + 1 != params.len() {
                return Err(self.err_here("the variadic parameter must be the last one"));
            }
        }
        Ok(params)
    }

    fn parse_typealias(&mut self) -> Result<Alias, ParseError> {
        let kw = self.consume(&TokenKind::TypeAlias, "expected 'typealias'")?;
        let name = self.consume_ident("expected typealias name")?;
        self.consume(&TokenKind::Eq, "expected '=' in typealias")?;
        let ty = self.parse_type()?;
        self.consume(&TokenKind::Semicolon, "expected ';' after typealias")?;
        Ok(Alias {
            name: name.lexeme.clone(),
            ty,
            span: span_of(&kw),
        })
    }

    fn parse_alias(&mut self) -> Result<Alias, ParseError> {
        let kw = self.consume(&TokenKind::Alias, "expected 'alias'")?;
        let name = self.consume_ident("expected alias name")?;
        self.consume(&TokenKind::Eq, "expected '=' in type alias")?;
        let ty = self.parse_type()?;
        self.consume(&TokenKind::Semicolon, "expected ';' after type alias")?;
        Ok(Alias {
            name: name.lexeme.clone(),
            ty,
            span: span_of(&kw),
        })
    }

    fn parse_function(&mut self) -> Result<Function, ParseError> {
        self.parse_function_with_export(false)
    }

    fn parse_attributed_function(&mut self) -> Result<Function, ParseError> {
        self.consume(&TokenKind::At, "expected '@'")?;
        let attr = self.consume_ident("expected attribute name")?;
        match attr.lexeme.as_str() {
            "c_export" => self.parse_function_with_export(true),
            "convention" => {
                self.consume(&TokenKind::LParen, "expected '(' after '@convention'")?;
                let convention = self.consume_ident("expected calling convention 'c'")?;
                if convention.lexeme != "c" {
                    return Err(self.err_at(&convention, "unsupported calling convention; expected 'c'"));
                }
                self.consume(&TokenKind::RParen, "expected ')' after calling convention")?;
                let mut function = self.parse_function()?;
                if function.name == "main" || !function.generic_params.is_empty()
                    || function.params.iter().any(|param| param.inout || param.variadic)
                {
                    return Err(self.err_at(&attr,
                        "'@convention(c)' requires a non-generic function without inout or variadics"));
                }
                function.c_convention = true;
                Ok(function)
            }
            "test" => {
                let mut function = self.parse_function()?;
                if function.name == "main" {
                    return Err(self.err_at(&attr, "'@test' cannot annotate the main entry point"));
                }
                if !function.params.is_empty() || !function.generic_params.is_empty()
                    || function.return_type != Type::Void
                {
                    return Err(self.err_at(&attr, "'@test' requires a parameterless function returning Void"));
                }
                function.is_test = true;
                Ok(function)
            }
            _ => Err(self.err_at(&attr, "unknown function attribute; expected '@c_export', '@convention(c)', or '@test'")),
        }
    }

    fn parse_extern_fn(&mut self) -> Result<ExternFn, ParseError> {
        let kw = self.consume(&TokenKind::Extern, "expected 'extern'")?;
        self.consume(&TokenKind::Fn, "expected 'fn' after 'extern'")?;
        let name = self.consume_ident("expected extern function name")?;
        self.consume(
            &TokenKind::LParen,
            "expected '(' after extern function name",
        )?;
        let params = self.parse_params_until_rparen()?;
        let return_type = if self.match_kind(&TokenKind::FatArrow) {
            self.parse_type()?
        } else {
            Type::Void
        };
        self.consume(&TokenKind::Semicolon, "expected ';' after extern function")?;
        Ok(ExternFn {
            name: name.lexeme.clone(),
            params,
            return_type,
            span: span_of(&kw),
        })
    }

    fn parse_function_with_export(&mut self, c_export: bool) -> Result<Function, ParseError> {
        let fn_tok = self.consume(&TokenKind::Fn, "expected 'fn'")?;
        let name_tok = self.consume_ident("expected function name")?;
        let generic_params = self.parse_generic_params()?;
        self.consume(&TokenKind::LParen, "expected '(' after function name")?;
        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                params.push(self.parse_param()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }
        let variadic_count = params.iter().filter(|p| p.variadic).count();
        if variadic_count > 1 {
            return Err(self.err_at(
                &name_tok,
                "a function can have at most one variadic parameter",
            ));
        }
        if let Some(pos) = params.iter().position(|p| p.variadic) {
            if pos + 1 != params.len() {
                return Err(self.err_at(&name_tok, "the variadic parameter must be the last one"));
            }
        }
        self.consume(&TokenKind::RParen, "expected ')' after parameters")?;
        let return_type = if self.match_kind(&TokenKind::FatArrow) {
            self.parse_type()?
        } else {
            Type::Void
        };
        let body = self.parse_block()?;
        Ok(Function {
            name: name_tok.lexeme.clone(),
            generic_params,
            params,
            return_type,
            body,
            c_export,
            is_test: false,
            c_convention: false,
            span: span_of(&fn_tok),
        })
    }

    fn parse_param(&mut self) -> Result<Param, ParseError> {
        let start = self.peek().clone();
        let first_tok = if self.check(&TokenKind::Underscore) {
            self.advance().clone()
        } else {
            self.consume_ident("expected parameter name")?
        };
        let first = first_tok.lexeme.clone();

        let (label, label_required, name) = if self.check(&TokenKind::Ident) {
            let name_tok = self.advance().clone();
            if first == "_" {
                (None, false, name_tok.lexeme.clone())
            } else {
                (Some(first), true, name_tok.lexeme.clone())
            }
        } else {
            if first == "_" {
                return Err(self.err_at(&first_tok, "expected a parameter name after '_'"));
            }
            // A single name can be used with or without its label at call sites.
            (Some(first.clone()), false, first)
        };

        self.consume(&TokenKind::Colon, "expected ':' after parameter name")?;
        let inout = self.match_kind(&TokenKind::Inout);
        let mut ty = self.parse_type()?;
        let variadic = self.match_kind(&TokenKind::DotDotDot);
        if variadic {
            ty = Type::Array(Box::new(ty));
        }

        let default = if self.match_kind(&TokenKind::Eq) {
            if inout {
                return Err(self.err_at(&start, "an 'inout' parameter cannot have a default value"));
            }
            if variadic {
                return Err(self.err_at(&start, "a variadic parameter cannot have a default value"));
            }
            Some(self.parse_expression()?)
        } else {
            None
        };

        Ok(Param {
            label,
            label_required,
            name,
            ty,
            default,
            variadic,
            inout,
            span: span_of(&start),
        })
    }

    /// A `fn` declared inside a block becomes a local constant holding a
    /// closure, so nested functions share the closure calling convention.
    fn parse_local_function(&mut self) -> Result<Stmt, ParseError> {
        let function = self.parse_function()?;
        let mut params = Vec::new();
        let mut param_types = Vec::new();
        for p in &function.params {
            if p.inout {
                return Err(ParseError {
                    message: "nested functions cannot take 'inout' parameters".into(),
                    line: p.span.line,
                    col: p.span.col,
                });
            }
            if p.default.is_some() {
                return Err(ParseError {
                    message: "nested functions cannot have default parameter values".into(),
                    line: p.span.line,
                    col: p.span.col,
                });
            }
            params.push(ClosureParam {
                name: p.name.clone(),
                ty: p.ty.clone(),
                span: p.span,
            });
            param_types.push(p.ty.clone());
        }
        let closure = Expr::Closure {
            captures: None,
            params,
            body: function.body.clone(),
            span: function.span,
        };
        Ok(Stmt::ConstDecl {
            name: function.name.clone(),
            ty: Some(Type::Function(
                param_types,
                Box::new(function.return_type.clone()),
            )),
            init: closure,
            span: function.span,
        })
    }

    fn looks_like_generic_call(&self) -> bool {
        if !self.check(&TokenKind::Lt) {
            return false;
        }
        let mut i = 0usize;
        let mut depth = 0usize;
        loop {
            let kind = &self.peek_at(i).kind;
            if *kind == TokenKind::Lt {
                depth += 1;
            } else if *kind == TokenKind::Gt {
                depth -= 1;
                if depth == 0 {
                    return self.check_at(i + 1, &TokenKind::LParen);
                }
            } else if *kind == TokenKind::Eof {
                return false;
            }
            i += 1;
        }
    }

    /// True when the `{` at the cursor opens a closure literal. This lets
    /// `while listo() { ... }` keep treating the brace as the loop body.
    fn looks_like_closure(&self) -> bool {
        if !self.check(&TokenKind::LBrace) {
            return false;
        }
        let mut i = 1;
        if self.check_at(i, &TokenKind::LBracket) {
            let mut depth = 0usize;
            loop {
                let kind = &self.peek_at(i).kind;
                if *kind == TokenKind::LBracket {
                    depth += 1;
                } else if *kind == TokenKind::RBracket {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                } else if *kind == TokenKind::Eof {
                    return false;
                }
                i += 1;
            }
        }
        if self.check_at(i, &TokenKind::LParen) {
            let mut depth = 0usize;
            loop {
                let kind = &self.peek_at(i).kind;
                if *kind == TokenKind::LParen {
                    depth += 1;
                } else if *kind == TokenKind::RParen {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                } else if *kind == TokenKind::Eof {
                    return false;
                }
                i += 1;
            }
        }
        self.check_at(i, &TokenKind::FatArrow)
    }

    /// Parse a closure after its opening brace has been consumed.
    fn parse_closure(
        &mut self,
        brace: &Token,
        captures: Option<Vec<String>>,
    ) -> Result<Expr, ParseError> {
        let captures = if captures.is_some() {
            captures
        } else if self.match_kind(&TokenKind::LBracket) {
            let mut names = Vec::new();
            if !self.check(&TokenKind::RBracket) {
                loop {
                    names.push(self.advance().lexeme.clone());
                    if !self.match_kind(&TokenKind::Comma) {
                        break;
                    }
                    if self.check(&TokenKind::RBracket) {
                        break;
                    }
                }
            }
            self.consume(&TokenKind::RBracket, "expected ']' after closure captures")?;
            Some(names)
        } else {
            None
        };

        let mut params = Vec::new();
        if self.match_kind(&TokenKind::LParen) {
            if !self.check(&TokenKind::RParen) {
                loop {
                    let name = self.advance().clone();
                    self.consume(
                        &TokenKind::Colon,
                        "expected ':' after closure parameter name",
                    )?;
                    let ty = self.parse_type()?;
                    params.push(ClosureParam {
                        name: name.lexeme.clone(),
                        ty,
                        span: span_of(&name),
                    });
                    if !self.match_kind(&TokenKind::Comma) {
                        break;
                    }
                    if self.check(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            self.consume(&TokenKind::RParen, "expected ')' after closure parameters")?;
        }
        self.consume(
            &TokenKind::FatArrow,
            "expected '=>' after closure parameters",
        )?;

        let mut statements = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            let starts_statement = matches!(
                self.peek().kind,
                TokenKind::Var
                    | TokenKind::Const
                    | TokenKind::Weak
                    | TokenKind::Unowned
                    | TokenKind::If
                    | TokenKind::While
                    | TokenKind::Repeat
                    | TokenKind::For
                    | TokenKind::Match
                    | TokenKind::Break
                    | TokenKind::Continue
                    | TokenKind::Fallthrough
                    | TokenKind::Show
                    | TokenKind::Return
                    | TokenKind::Fn
            );
            if starts_statement {
                statements.push(self.parse_statement()?);
                continue;
            }

            let expr = self.parse_expression()?;
            if let Some(stmt) = self.assignment_stmt(expr.clone())? {
                statements.push(stmt);
            } else if self.match_kind(&TokenKind::Semicolon) {
                if matches!(
                    expr,
                    Expr::Call { .. } | Expr::MethodCall { .. } | Expr::OptionalMethodCall { .. }
                ) {
                    statements.push(Stmt::Expr(expr));
                } else {
                    return Err(ParseError {
                        message: "expression statements are not supported; only function calls are allowed".into(),
                        line: expr.span().line,
                        col: expr.span().col,
                    });
                }
            } else if self.check(&TokenKind::RBrace) {
                let span = expr.span();
                statements.push(Stmt::Return {
                    value: Some(expr),
                    span,
                });
            } else {
                return Err(self.err_here("expected ';' or '}' in closure body"));
            }
        }
        self.consume(&TokenKind::RBrace, "expected '}' after closure body")?;
        Ok(Expr::Closure {
            captures,
            params,
            body: Block {
                statements,
                span: span_of(brace),
            },
            span: span_of(brace),
        })
    }

    fn parse_storage(&mut self) -> Storage {
        if self.match_kind(&TokenKind::Weak) {
            Storage::Weak
        } else if self.match_kind(&TokenKind::Unowned) {
            Storage::Unowned
        } else {
            Storage::Strong
        }
    }

    fn parse_type(&mut self) -> Result<Type, ParseError> {
        let tok = self.advance().clone();
        let mut ty = match tok.kind {
            TokenKind::IntType => Type::Int,
            TokenKind::Int8Type => Type::Int8,
            TokenKind::Int16Type => Type::Int16,
            TokenKind::Int32Type => Type::Int32,
            TokenKind::Int64Type => Type::Int64,
            TokenKind::UIntType => Type::UInt,
            TokenKind::UInt8Type => Type::UInt8,
            TokenKind::UInt16Type => Type::UInt16,
            TokenKind::UInt32Type => Type::UInt32,
            TokenKind::UInt64Type => Type::UInt64,
            TokenKind::DoubleType => Type::Double,
            TokenKind::FloatType => Type::Float,
            TokenKind::CharType => Type::Character,
            TokenKind::BoolType => Type::Bool,
            TokenKind::StringType => Type::String,
            TokenKind::VoidType => Type::Void,
            TokenKind::PtrType => {
                if self.match_kind(&TokenKind::LBracket) {
                    let inner = self.parse_type()?;
                    self.consume(&TokenKind::RBracket, "expected ']' after pointer element type")?;
                    Type::Pointer(Box::new(inner))
                } else {
                    Type::Ptr
                }
            }
            TokenKind::ListType => {
                self.consume(&TokenKind::LBracket, "expected '[' after 'List'")?;
                let inner = self.parse_type()?;
                self.consume(&TokenKind::RBracket, "expected ']' after list element type")?;
                Type::Array(Box::new(inner))
            }
            TokenKind::MapType => {
                self.consume(&TokenKind::LBracket, "expected '[' after 'Map'")?;
                let key = self.parse_type()?;
                self.consume(
                    &TokenKind::Comma,
                    "expected ',' between map key and value types",
                )?;
                let value = self.parse_type()?;
                self.consume(&TokenKind::RBracket, "expected ']' after map types")?;
                Type::Dictionary(Box::new(key), Box::new(value))
            }
            TokenKind::Fn => {
                self.consume(&TokenKind::LParen, "expected '(' in C function type")?;
                let mut params = Vec::new();
                if !self.check(&TokenKind::RParen) {
                    loop {
                        params.push(self.parse_type()?);
                        if !self.match_kind(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.consume(&TokenKind::RParen, "expected ')' in C function type")?;
                let ret = if self.match_kind(&TokenKind::FatArrow) {
                    self.parse_type()?
                } else {
                    Type::Void
                };
                Type::CFunction(params, Box::new(ret))
            }
            TokenKind::LParen => {
                let mut items = Vec::new();
                if !self.check(&TokenKind::RParen) {
                    loop {
                        items.push(self.parse_type()?);
                        if !self.match_kind(&TokenKind::Comma) {
                            break;
                        }
                        if self.check(&TokenKind::RParen) {
                            break;
                        }
                    }
                }
                self.consume(&TokenKind::RParen, "expected ')' after tuple type")?;
                if self.match_kind(&TokenKind::FatArrow) {
                    let ret = self.parse_type()?;
                    Type::Function(items, Box::new(ret))
                } else if items.is_empty() {
                    Type::Void
                } else {
                    Type::Tuple(items)
                }
            }
            TokenKind::Ident => {
                let mut name = tok.lexeme.clone();
                while self.match_kind(&TokenKind::Dot) {
                    let part = self.consume_ident("expected nested type name after '.'")?;
                    name.push('.');
                    name.push_str(&part.lexeme);
                }
                let args = self.parse_type_args()?;
                Type::Named(name, args)
            }
            TokenKind::SelfKw => Type::Named("Self".into(), Vec::new()),
            _ => {
                return Err(self.err_at(
                    &tok,
                    "expected a type (for example Int, String, List[Int], or (Int, String))",
                ));
            }
        };
        loop {
            if self.match_kind(&TokenKind::Question) {
                ty = Type::Optional(Box::new(ty));
            } else if self.match_kind(&TokenKind::QuestionQuestion) {
                ty = Type::Optional(Box::new(Type::Optional(Box::new(ty))));
            } else {
                break;
            }
        }
        Ok(ty)
    }

    fn parse_block(&mut self) -> Result<Block, ParseError> {
        let brace = self.consume(&TokenKind::LBrace, "expected '{'")?;
        let mut statements = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            statements.push(self.parse_statement()?);
        }
        self.consume(&TokenKind::RBrace, "expected '}'")?;
        Ok(Block {
            statements,
            span: span_of(&brace),
        })
    }

    /// Parses `=`, `+=`, `-=`, `*=`, `/=`, or `%=` after an expression that
    /// may be an assignment target. Compound operators are desugared to the
    /// corresponding binary expression over the target.
    fn assignment_stmt(&mut self, expr: Expr) -> Result<Option<Stmt>, ParseError> {
        let compound = if self.match_kind(&TokenKind::Eq) {
            Some(None)
        } else if self.match_kind(&TokenKind::PlusEq) {
            Some(Some(BinaryOp::Add))
        } else if self.match_kind(&TokenKind::MinusEq) {
            Some(Some(BinaryOp::Sub))
        } else if self.match_kind(&TokenKind::StarEq) {
            Some(Some(BinaryOp::Mul))
        } else if self.match_kind(&TokenKind::SlashEq) {
            Some(Some(BinaryOp::Div))
        } else if self.match_kind(&TokenKind::PercentEq) {
            Some(Some(BinaryOp::Mod))
        } else {
            None
        };
        let Some(compound) = compound else {
            return Ok(None);
        };
        let rhs = self.parse_expression()?;
        self.consume(&TokenKind::Semicolon, "expected ';' after assignment")?;
        let span = expr.span();
        let value = match compound {
            Some(op) => {
                let left = match &expr {
                    Expr::Subscript { base, index, span } => Expr::Subscript {
                        base: base.clone(),
                        index: Box::new(Expr::AssignmentIndex(index.span())),
                        span: *span,
                    },
                    _ => expr.clone(),
                };
                Expr::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(rhs),
                    span,
                }
            }
            None => rhs,
        };
        let stmt = match expr {
            Expr::Ident(name, _) => Stmt::Assign { name, value, span },
            Expr::Subscript { base, index, span } => match *base {
                Expr::Ident(name, _) => Stmt::IndexAssign {
                    base: name,
                    index: *index,
                    value,
                    span,
                },
                _ => {
                    return Err(ParseError {
                        message: "subscript assignment target must be a variable".into(),
                        line: span.line,
                        col: span.col,
                    });
                }
            },
            Expr::FieldAccess { base, field, span } => match *base {
                Expr::Ident(name, _) => Stmt::FieldAssign {
                    base: name,
                    field,
                    value,
                    span,
                },
                _ => {
                    return Err(ParseError {
                        message: "field assignment target must be a variable".into(),
                        line: span.line,
                        col: span.col,
                    });
                }
            },
            other => {
                return Err(ParseError {
                    message: "invalid assignment target".into(),
                    line: other.span().line,
                    col: other.span().col,
                });
            }
        };
        Ok(Some(stmt))
    }

    fn parse_statement(&mut self) -> Result<Stmt, ParseError> {
        // Labeled loop or match: `nombre: while ...`, `nombre: for ...`,
        // `nombre: repeat ...`, or `nombre: match ...`.
        if self.check(&TokenKind::Ident) && self.check_at(1, &TokenKind::Colon) {
            let target = self.peek_at(2).kind.clone();
            if matches!(
                target,
                TokenKind::While | TokenKind::For | TokenKind::Repeat | TokenKind::Match
            ) {
                let label_tok = self.advance().clone();
                self.advance(); // ':'
                let label = Some(label_tok.lexeme.clone());
                return match self.peek().kind {
                    TokenKind::While => self.parse_while(label),
                    TokenKind::For => self.parse_for(label),
                    TokenKind::Repeat => self.parse_repeat(label),
                    TokenKind::Match => self.parse_match(label),
                    _ => unreachable!(),
                };
            }
        }

        if self.check(&TokenKind::Weak) || self.check(&TokenKind::Unowned) {
            let storage = self.parse_storage();
            return self.parse_decl(true, storage);
        }
        if self.check(&TokenKind::Var) {
            return self.parse_decl(true, Storage::Strong);
        }
        if self.check(&TokenKind::Const) {
            return self.parse_decl(false, Storage::Strong);
        }
        if self.check(&TokenKind::If) {
            return self.parse_if();
        }
        if self.check(&TokenKind::While) {
            return self.parse_while(None);
        }
        if self.check(&TokenKind::Repeat) {
            return self.parse_repeat(None);
        }
        if self.check(&TokenKind::For) {
            return self.parse_for(None);
        }
        if self.check(&TokenKind::Match) {
            return self.parse_match(None);
        }
        if self.check(&TokenKind::Break) {
            return self.parse_break();
        }
        if self.check(&TokenKind::Continue) {
            return self.parse_continue();
        }
        if self.check(&TokenKind::Fallthrough) {
            return self.parse_fallthrough();
        }
        if self.check(&TokenKind::Show) {
            return self.parse_show();
        }
        if self.check(&TokenKind::Return) {
            return self.parse_return();
        }
        if self.check(&TokenKind::Fn) {
            return self.parse_local_function();
        }

        // Assignment, subscript assignment, or an expression statement.
        if self.check(&TokenKind::Ident)
            || self.check(&TokenKind::SelfKw)
            || self.check(&TokenKind::Super)
        {
            let expr = self.parse_expression()?;
            if let Some(stmt) = self.assignment_stmt(expr.clone())? {
                return Ok(stmt);
            }
            if matches!(
                expr,
                Expr::Call { .. } | Expr::MethodCall { .. } | Expr::OptionalMethodCall { .. }
            ) {
                self.consume(
                    &TokenKind::Semicolon,
                    "expected ';' after expression statement",
                )?;
                return Ok(Stmt::Expr(expr));
            }
            return Err(ParseError {
                message: "expression statements are not supported; only function calls are allowed"
                    .into(),
                line: expr.span().line,
                col: expr.span().col,
            });
        }

        let expr = self.parse_expression()?;
        if matches!(
            expr,
            Expr::Call { .. } | Expr::MethodCall { .. } | Expr::OptionalMethodCall { .. }
        ) {
            self.consume(
                &TokenKind::Semicolon,
                "expected ';' after expression statement",
            )?;
            Ok(Stmt::Expr(expr))
        } else {
            Err(ParseError {
                message: "expression statements are not supported; only function calls are allowed"
                    .into(),
                line: expr.span().line,
                col: expr.span().col,
            })
        }
    }

    fn parse_decl(&mut self, mutable: bool, storage: Storage) -> Result<Stmt, ParseError> {
        let keyword = if mutable {
            TokenKind::Var
        } else {
            TokenKind::Const
        };
        let what = if mutable { "variable" } else { "const" };
        let kw = self.consume(
            &keyword,
            if mutable {
                "expected 'var'"
            } else {
                "expected 'const'"
            },
        )?;

        if self.match_kind(&TokenKind::LParen) {
            let mut names = Vec::new();
            if !self.check(&TokenKind::RParen) {
                loop {
                    let name = self.consume_ident("expected name in tuple declaration")?;
                    names.push(name.lexeme.clone());
                    if !self.match_kind(&TokenKind::Comma) {
                        break;
                    }
                    if self.check(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            self.consume(&TokenKind::RParen, "expected ')' after tuple declaration")?;
            if names.len() < 2 {
                return Err(ParseError {
                    message: "tuple declarations need at least two names".into(),
                    line: kw.line,
                    col: kw.col,
                });
            }
            let ty = if self.match_kind(&TokenKind::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            self.consume(&TokenKind::Eq, "expected '=' in tuple declaration")?;
            let init = self.parse_expression()?;
            self.consume(
                &TokenKind::Semicolon,
                "expected ';' after tuple declaration",
            )?;
            return Ok(Stmt::TupleDecl {
                names,
                ty,
                init,
                mutable,
                span: span_of(&kw),
            });
        }

        let name = self.consume_ident(&format!("expected {what} name"))?;
        let ty = if self.match_kind(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.consume(&TokenKind::Eq, "expected '=' in declaration")?;
        let init = self.parse_expression()?;
        self.consume(&TokenKind::Semicolon, "expected ';' after declaration")?;
        if mutable {
            Ok(Stmt::VarDecl {
                name: name.lexeme.clone(),
                ty,
                init,
                storage,
                span: span_of(&kw),
            })
        } else {
            Ok(Stmt::ConstDecl {
                name: name.lexeme.clone(),
                ty,
                init,
                span: span_of(&kw),
            })
        }
    }

    fn parse_if(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::If, "expected 'if'")?;
        self.consume(&TokenKind::LParen, "expected '(' after 'if'")?;

        if self.check(&TokenKind::Const) || self.check(&TokenKind::Var) {
            let mutable = self.match_kind(&TokenKind::Var);
            if !mutable {
                self.consume(&TokenKind::Const, "expected 'const' or 'var' after 'if ('")?;
            }
            let name = self.consume_ident("expected optional binding name")?;
            self.consume(&TokenKind::Eq, "expected '=' in optional binding")?;
            let value = self.parse_expression()?;
            self.consume(
                &TokenKind::RParen,
                "expected ')' after optional binding",
            )?;
            let then_block = self.parse_block()?;
            let else_block = self.parse_else_block(&kw)?;
            return Ok(Stmt::IfLet {
                name: name.lexeme.clone(),
                mutable,
                value,
                then_block,
                else_block,
                span: span_of(&kw),
            });
        }

        let cond = self.parse_expression()?;
        self.consume(&TokenKind::RParen, "expected ')' after if condition")?;
        let then_block = self.parse_block()?;
        let else_block = self.parse_else_block(&kw)?;
        Ok(Stmt::If {
            cond,
            then_block,
            else_block,
            span: span_of(&kw),
        })
    }

    fn parse_else_block(&mut self, kw: &Token) -> Result<Option<Block>, ParseError> {
        if !self.match_kind(&TokenKind::Else) {
            return Ok(None);
        }
        if self.check(&TokenKind::If) {
            let if_stmt = self.parse_if()?;
            let span = if let Stmt::If { span, .. } | Stmt::IfLet { span, .. } = &if_stmt {
                *span
            } else {
                span_of(kw)
            };
            Ok(Some(Block {
                statements: vec![if_stmt],
                span,
            }))
        } else {
            Ok(Some(self.parse_block()?))
        }
    }

    fn parse_while(&mut self, label: Option<String>) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::While, "expected 'while'")?;
        let cond = self.parse_expression()?;
        let body = self.parse_block()?;
        Ok(Stmt::While {
            label,
            cond,
            body,
            span: span_of(&kw),
        })
    }

    fn parse_repeat(&mut self, label: Option<String>) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Repeat, "expected 'repeat'")?;
        let body = self.parse_block()?;
        self.consume(&TokenKind::While, "expected 'while' after 'repeat' block")?;
        let cond = self.parse_expression()?;
        self.consume(&TokenKind::Semicolon, "expected ';' after repeat-while")?;
        Ok(Stmt::RepeatWhile {
            label,
            body,
            cond,
            span: span_of(&kw),
        })
    }

    fn parse_for(&mut self, label: Option<String>) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::For, "expected 'for'")?;
        let bindings = if self.match_kind(&TokenKind::LParen) {
            let mut names = Vec::new();
            if !self.check(&TokenKind::RParen) {
                loop {
                    names.push(
                        self.consume_ident("expected loop variable name")?
                            .lexeme
                            .clone(),
                    );
                    if !self.match_kind(&TokenKind::Comma) {
                        break;
                    }
                    if self.check(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            self.consume(&TokenKind::RParen, "expected ')' after loop variables")?;
            names
        } else {
            vec![
                self.consume_ident("expected loop variable name")?
                    .lexeme
                    .clone(),
            ]
        };
        if bindings.is_empty() {
            return Err(self.err_at(&kw, "for-in requires at least one loop variable"));
        }
        self.consume(&TokenKind::In, "expected 'in' after loop variable")?;
        let iterable = self.parse_expression()?;
        let body = self.parse_block()?;
        Ok(Stmt::ForIn {
            label,
            bindings,
            iterable,
            body,
            span: span_of(&kw),
        })
    }

    fn parse_match(&mut self, label: Option<String>) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Match, "expected 'match'")?;
        let subject = self.parse_expression()?;
        self.consume(&TokenKind::LBrace, "expected '{' after match subject")?;

        let mut arms = Vec::new();
        let mut seen_default = false;
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            let arm_tok = self.peek().clone();
            if self.match_kind(&TokenKind::Default) {
                if seen_default {
                    return Err(self.err_at(&arm_tok, "duplicate 'default' arm"));
                }
                seen_default = true;
                self.consume(&TokenKind::Colon, "expected ':' after 'default'")?;
                let body = self.parse_match_arm_body()?;
                arms.push(MatchArm {
                    patterns: Vec::new(),
                    is_default: true,
                    body,
                    span: span_of(&arm_tok),
                });
            } else if self.match_kind(&TokenKind::When) {
                let mut patterns = Vec::new();
                loop {
                    patterns.push(self.parse_pattern()?);
                    if !self.match_kind(&TokenKind::Comma) {
                        break;
                    }
                }
                self.consume(&TokenKind::Colon, "expected ':' after 'when' patterns")?;
                let body = self.parse_match_arm_body()?;
                arms.push(MatchArm {
                    patterns,
                    is_default: false,
                    body,
                    span: span_of(&arm_tok),
                });
            } else {
                return Err(self.err_here("expected 'when' or 'default' in match"));
            }
        }
        self.consume(&TokenKind::RBrace, "expected '}' after match")?;

        if arms.is_empty() {
            return Err(self.err_at(&kw, "match requires at least one arm"));
        }

        Ok(Stmt::Match {
            label,
            subject,
            arms,
            span: span_of(&kw),
        })
    }

    fn parse_match_arm_body(&mut self) -> Result<Block, ParseError> {
        let start = self.peek().clone();
        let mut statements = Vec::new();
        while !self.check(&TokenKind::When)
            && !self.check(&TokenKind::Default)
            && !self.check(&TokenKind::RBrace)
            && !self.check(&TokenKind::Eof)
        {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            statements.push(self.parse_statement()?);
        }
        Ok(Block {
            statements,
            span: span_of(&start),
        })
    }

    fn parse_pattern(&mut self) -> Result<Pattern, ParseError> {
        let tok = self.peek().clone();
        if self.match_kind(&TokenKind::Underscore) {
            return Ok(Pattern::Wildcard(span_of(&tok)));
        }
        if self.check(&TokenKind::Nil) {
            self.advance();
            return Ok(Pattern::Nil(span_of(&tok)));
        }
        if self.check(&TokenKind::Ident) && self.check_at(1, &TokenKind::Dot) {
            let enum_name = self.advance().lexeme.clone();
            self.advance(); // '.'
            let case_name = self.consume_ident("expected case name after '.'")?;
            let mut args = Vec::new();
            if self.match_kind(&TokenKind::LParen) {
                if !self.check(&TokenKind::RParen) {
                    loop {
                        args.push(self.parse_pattern()?);
                        if !self.match_kind(&TokenKind::Comma) {
                            break;
                        }
                        if self.check(&TokenKind::RParen) {
                            break;
                        }
                    }
                }
                self.consume(&TokenKind::RParen, "expected ')' after enum pattern")?;
            }
            return Ok(Pattern::Enum {
                enum_name,
                case_name: case_name.lexeme.clone(),
                args,
                span: span_of(&tok),
            });
        }
        if self.check(&TokenKind::LParen) {
            self.advance();
            let mut items = Vec::new();
            if !self.check(&TokenKind::RParen) {
                loop {
                    items.push(self.parse_pattern()?);
                    if !self.match_kind(&TokenKind::Comma) {
                        break;
                    }
                    if self.check(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            self.consume(&TokenKind::RParen, "expected ')' after tuple pattern")?;
            return Ok(Pattern::Tuple(items, span_of(&tok)));
        }
        let expr = self.parse_expression()?;
        Ok(Pattern::Expr(expr))
    }

    fn parse_break(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Break, "expected 'break'")?;
        let label = if self.check(&TokenKind::Ident) {
            Some(self.advance().lexeme.clone())
        } else {
            None
        };
        self.consume(&TokenKind::Semicolon, "expected ';' after break")?;
        Ok(Stmt::Break {
            label,
            span: span_of(&kw),
        })
    }

    fn parse_continue(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Continue, "expected 'continue'")?;
        let label = if self.check(&TokenKind::Ident) {
            Some(self.advance().lexeme.clone())
        } else {
            None
        };
        self.consume(&TokenKind::Semicolon, "expected ';' after continue")?;
        Ok(Stmt::Continue {
            label,
            span: span_of(&kw),
        })
    }

    fn parse_fallthrough(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Fallthrough, "expected 'fallthrough'")?;
        self.consume(&TokenKind::Semicolon, "expected ';' after fallthrough")?;
        Ok(Stmt::Fallthrough(span_of(&kw)))
    }

    fn parse_show(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Show, "expected 'show'")?;
        self.consume(&TokenKind::LParen, "expected '(' after 'show'")?;
        let value = self.parse_expression()?;
        self.consume(&TokenKind::RParen, "expected ')' after show argument")?;
        self.consume(&TokenKind::Semicolon, "expected ';' after show statement")?;
        Ok(Stmt::Show {
            value,
            span: span_of(&kw),
        })
    }

    fn parse_return(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Return, "expected 'return'")?;
        let value = if self.check(&TokenKind::Semicolon)
            || self.check(&TokenKind::RBrace)
            || self.check(&TokenKind::Eof)
        {
            None
        } else {
            let expr = self.parse_expression()?;
            match expr {
                Expr::Group(inner, _) => Some(*inner),
                // `(a, b)` is a tuple, not a wrapping group.
                Expr::Tuple(..) => Some(expr),
                other => {
                    return Err(ParseError {
                        message: "return values must be wrapped in parentheses: 'return (value);'"
                            .into(),
                        line: other.span().line,
                        col: other.span().col,
                    });
                }
            }
        };
        self.consume(&TokenKind::Semicolon, "expected ';' after return statement")?;
        Ok(Stmt::Return {
            value,
            span: span_of(&kw),
        })
    }

    fn parse_expression(&mut self) -> Result<Expr, ParseError> {
        self.parse_logical_or()
    }

    fn parse_logical_or(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_logical_and()?;
        while self.match_kind(&TokenKind::PipePipe) {
            let right = self.parse_logical_and()?;
            let span = expr.span();
            expr = Expr::Binary {
                op: BinaryOp::Or,
                left: Box::new(expr),
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_logical_and(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_bitwise_or()?;
        while self.match_kind(&TokenKind::AmpAmp) {
            let right = self.parse_bitwise_or()?;
            let span = expr.span();
            expr = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(expr),
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_bitwise_or(&mut self) -> Result<Expr, ParseError> {
        self.parse_bitwise_chain(Self::parse_bitwise_xor, TokenKind::Pipe, BinaryOp::BitOr)
    }

    fn parse_bitwise_xor(&mut self) -> Result<Expr, ParseError> {
        self.parse_bitwise_chain(Self::parse_bitwise_and, TokenKind::Caret, BinaryOp::BitXor)
    }

    fn parse_bitwise_and(&mut self) -> Result<Expr, ParseError> {
        self.parse_bitwise_chain(Self::parse_range, TokenKind::Amp, BinaryOp::BitAnd)
    }

    fn parse_bitwise_chain(
        &mut self,
        parse_operand: fn(&mut Self) -> Result<Expr, ParseError>,
        token: TokenKind,
        op: BinaryOp,
    ) -> Result<Expr, ParseError> {
        let mut left = parse_operand(self)?;
        while self.match_kind(&token) {
            let right = parse_operand(self)?;
            let span = left.span();
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                span,
            };
        }
        Ok(left)
    }

    fn parse_range(&mut self) -> Result<Expr, ParseError> {
        let start = self.parse_equality()?;
        let inclusive = if self.match_kind(&TokenKind::DotDotLt) {
            false
        } else if self.match_kind(&TokenKind::DotDotDot) {
            true
        } else {
            return Ok(start);
        };
        let end = self.parse_equality()?;
        let span = start.span();
        Ok(Expr::Range {
            start: Box::new(start),
            end: Box::new(end),
            inclusive,
            span,
        })
    }

    fn parse_equality(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_comparison()?;
        while let Some(op) = self.match_binary(&[TokenKind::EqEq, TokenKind::BangEq]) {
            let right = self.parse_comparison()?;
            let span = expr.span();
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_cast()?;
        while let Some(op) =
            self.match_binary(&[TokenKind::Lt, TokenKind::Lte, TokenKind::Gt, TokenKind::Gte])
        {
            let right = self.parse_cast()?;
            let span = expr.span();
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_cast(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_nil_coalesce()?;
        loop {
            if self.match_kind(&TokenKind::Is) {
                let ty = self.parse_type()?;
                let span = expr.span();
                expr = Expr::Is {
                    value: Box::new(expr),
                    ty,
                    span,
                };
            } else if self.match_kind(&TokenKind::As) {
                let mode = if self.match_kind(&TokenKind::Question) {
                    CastMode::Optional
                } else if self.match_kind(&TokenKind::Bang) {
                    CastMode::Forced
                } else {
                    CastMode::Static
                };
                let ty = self.parse_type()?;
                let span = expr.span();
                expr = Expr::Cast {
                    value: Box::new(expr),
                    ty,
                    mode,
                    span,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_nil_coalesce(&mut self) -> Result<Expr, ParseError> {
        let left = self.parse_term()?;
        if self.match_kind(&TokenKind::QuestionQuestion) {
            let right = self.parse_nil_coalesce()?;
            let span = left.span();
            return Ok(Expr::NilCoalesce {
                left: Box::new(left),
                right: Box::new(right),
                span,
            });
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_factor()?;
        while let Some(op) = self.match_binary(&[
            TokenKind::Plus,
            TokenKind::Minus,
            TokenKind::PlusPercent,
            TokenKind::MinusPercent,
        ]) {
            let right = self.parse_factor()?;
            let span = expr.span();
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_factor(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_unary()?;
        while let Some(op) = self.match_binary(&[
            TokenKind::Star,
            TokenKind::Slash,
            TokenKind::Percent,
            TokenKind::StarPercent,
        ]) {
            let right = self.parse_unary()?;
            let span = expr.span();
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        if self.match_kind(&TokenKind::Bang) {
            let op_tok = self.previous().clone();
            let expr = self.parse_unary()?;
            let span = span_of(&op_tok);
            return Ok(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(expr),
                span,
            });
        }
        if self.match_kind(&TokenKind::Minus) {
            let op_tok = self.previous().clone();
            let expr = self.parse_unary()?;
            let span = span_of(&op_tok);
            return Ok(Expr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(expr),
                span,
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.match_kind(&TokenKind::LBracket) {
                let index = self.parse_expression()?;
                self.consume(&TokenKind::RBracket, "expected ']' after subscript")?;
                let span = expr.span();
                expr = Expr::Subscript {
                    base: Box::new(expr),
                    index: Box::new(index),
                    span,
                };
            } else if self.match_kind(&TokenKind::QuestionDot) {
                let member = self.advance().clone();
                if member.kind != TokenKind::Ident {
                    return Err(self.err_at(&member, "expected a field name or method after '?.'"));
                }
                let span = expr.span();
                if self.check(&TokenKind::LParen) {
                    let mut args = self.parse_call_args()?;
                    if self.looks_like_closure() {
                        let brace = self.advance().clone();
                        let closure = self.parse_closure(&brace, None)?;
                        args.push(CallArg {
                            label: None,
                            value: closure,
                            inout: false,
                        });
                    }
                    expr = Expr::OptionalMethodCall {
                        base: Box::new(expr),
                        method: member.lexeme.clone(),
                        args,
                        span,
                    };
                } else {
                    expr = Expr::OptionalFieldAccess {
                        base: Box::new(expr),
                        field: member.lexeme.clone(),
                        span,
                    };
                }
            } else if self.match_kind(&TokenKind::Dot) {
                let member = self.advance().clone();
                if member.kind == TokenKind::Int {
                    let index: usize = member
                        .lexeme
                        .parse()
                        .map_err(|_| self.err_at(&member, "invalid tuple index"))?;
                    let span = expr.span();
                    expr = Expr::TupleIndex {
                        base: Box::new(expr),
                        index,
                        span,
                    };
                } else if matches!(member.kind, TokenKind::Ident | TokenKind::Init) {
                    let span = expr.span();
                    if self.check(&TokenKind::LParen) {
                        let mut args = self.parse_call_args()?;
                        if self.looks_like_closure() {
                            let brace = self.advance().clone();
                            let closure = self.parse_closure(&brace, None)?;
                            args.push(CallArg {
                                label: None,
                                value: closure,
                                inout: false,
                            });
                        }
                        expr = Expr::MethodCall {
                            base: Box::new(expr),
                            method: member.lexeme.clone(),
                            args,
                            span,
                        };
                    } else {
                        expr = Expr::FieldAccess {
                            base: Box::new(expr),
                            field: member.lexeme.clone(),
                            span,
                        };
                    }
                } else {
                    return Err(
                        self.err_at(&member, "expected a field name or tuple index after '.'")
                    );
                }
            } else if self.match_kind(&TokenKind::Bang) {
                let tok = self.previous().clone();
                expr = Expr::ForceUnwrap(Box::new(expr), span_of(&tok));
            } else if self.match_kind(&TokenKind::Question) {
                let tok = self.previous().clone();
                expr = Expr::TryPropagate(Box::new(expr), span_of(&tok));
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let tok = self.advance().clone();
        match tok.kind {
            TokenKind::LBrace => self.parse_closure(&tok, None),
            TokenKind::Int => {
                let val: i64 = tok
                    .lexeme
                    .parse()
                    .map_err(|e: std::num::ParseIntError| match e.kind() {
                        std::num::IntErrorKind::PosOverflow
                        | std::num::IntErrorKind::NegOverflow => {
                            self.err_at(&tok, "integer literal out of range for Int")
                        }
                        _ => self.err_at(&tok, "invalid integer literal"),
                    })?;
                Ok(Expr::Int(val, span_of(&tok)))
            }
            TokenKind::Float => {
                let val: f64 = tok
                    .lexeme
                    .parse()
                    .map_err(|_| self.err_at(&tok, "invalid floating-point literal"))?;
                if !val.is_finite() {
                    return Err(self.err_at(&tok, "floating-point literal out of range"));
                }
                Ok(Expr::Float(val, span_of(&tok)))
            }
            TokenKind::Char => {
                let ch = tok
                    .lexeme
                    .chars()
                    .next()
                    .ok_or_else(|| self.err_at(&tok, "invalid character literal"))?;
                Ok(Expr::Char(ch, span_of(&tok)))
            }
            TokenKind::SelfKw => Ok(Expr::Ident("self".into(), span_of(&tok))),
            TokenKind::Super => Ok(Expr::Ident("super".into(), span_of(&tok))),
            TokenKind::True => Ok(Expr::Bool(true, span_of(&tok))),
            TokenKind::False => Ok(Expr::Bool(false, span_of(&tok))),
            TokenKind::Nil => Ok(Expr::Nil(span_of(&tok))),
            TokenKind::String => Ok(Expr::String(tok.lexeme.clone(), span_of(&tok))),
            TokenKind::InterpolatedString => {
                let mut parts = Vec::new();
                for segment in &tok.segments {
                    match segment {
                        velo_lexer::StringSegment::Literal(s) => {
                            parts.push(InterpPart::Literal(s.clone()));
                        }
                        velo_lexer::StringSegment::Interp(src) => {
                            let tokens = Lexer::new(src).tokenize().map_err(|e| ParseError {
                                message: format!("in string interpolation: {}", e.message),
                                line: tok.line,
                                col: tok.col,
                            })?;
                            let expr =
                                Parser::new(tokens).parse_expression_only().map_err(|e| {
                                    ParseError {
                                        message: format!("in string interpolation: {}", e.message),
                                        line: tok.line,
                                        col: tok.col,
                                    }
                                })?;
                            parts.push(InterpPart::Expr(expr));
                        }
                    }
                }
                Ok(Expr::Interpolation(parts, span_of(&tok)))
            }
            TokenKind::Ident => {
                let type_args = if self.looks_like_generic_call() {
                    self.parse_type_args()?
                } else {
                    Vec::new()
                };
                if self.check(&TokenKind::LParen) {
                    let mut args = self.parse_call_args()?;
                    if self.looks_like_closure() {
                        let brace = self.advance().clone();
                        let closure = self.parse_closure(&brace, None)?;
                        args.push(CallArg {
                            label: None,
                            value: closure,
                            inout: false,
                        });
                    }
                    Ok(Expr::Call {
                        callee: tok.lexeme.clone(),
                        type_args,
                        args,
                        span: span_of(&tok),
                    })
                } else if !type_args.is_empty() {
                    Err(self.err_at(&tok, "expected '(' after generic type arguments"))
                } else {
                    Ok(Expr::Ident(tok.lexeme.clone(), span_of(&tok)))
                }
            }
            TokenKind::IntType
            | TokenKind::Int8Type
            | TokenKind::Int16Type
            | TokenKind::Int32Type
            | TokenKind::Int64Type
            | TokenKind::UIntType
            | TokenKind::UInt8Type
            | TokenKind::UInt16Type
            | TokenKind::UInt32Type
            | TokenKind::UInt64Type
            | TokenKind::DoubleType
            | TokenKind::FloatType
            | TokenKind::CharType
            | TokenKind::BoolType
            | TokenKind::StringType => {
                let name = type_keyword_name(&tok.kind).expect("type keyword");
                if self.check(&TokenKind::LParen) {
                    let args = self.parse_call_args()?;
                    Ok(Expr::Call {
                        callee: name.to_string(),
                        type_args: Vec::new(),
                        args,
                        span: span_of(&tok),
                    })
                } else {
                    Err(self.err_at(
                        &tok,
                        &format!(
                            "'{}' is a type; use it in a conversion such as {}(value)",
                            name, name
                        ),
                    ))
                }
            }
            TokenKind::LParen => {
                if self.check(&TokenKind::RParen) {
                    self.advance();
                    return Ok(Expr::Tuple(Vec::new(), span_of(&tok)));
                }
                let first = self.parse_expression()?;
                if self.match_kind(&TokenKind::Comma) {
                    let mut items = vec![first];
                    while !self.check(&TokenKind::RParen) {
                        items.push(self.parse_expression()?);
                        if !self.match_kind(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.consume(&TokenKind::RParen, "expected ')' after tuple")?;
                    Ok(Expr::Tuple(items, span_of(&tok)))
                } else {
                    self.consume(&TokenKind::RParen, "expected ')' after expression")?;
                    Ok(Expr::Group(Box::new(first), span_of(&tok)))
                }
            }
            TokenKind::LBracket => self.parse_collection_literal(span_of(&tok)),
            _ => Err(self.err_at(&tok, "expected expression")),
        }
    }

    fn parse_call_args(&mut self) -> Result<Vec<CallArg>, ParseError> {
        self.consume(&TokenKind::LParen, "expected '('")?;
        let mut args = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                let inout = self.match_kind(&TokenKind::Amp);
                let label = if self.check(&TokenKind::Ident) && self.check_at(1, &TokenKind::Colon)
                {
                    let label = self.advance().lexeme.clone();
                    self.advance(); // ':'
                    Some(label)
                } else {
                    None
                };
                let value = self.parse_expression()?;
                args.push(CallArg {
                    label,
                    value,
                    inout,
                });
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }
        self.consume(&TokenKind::RParen, "expected ')' after arguments")?;
        Ok(args)
    }

    fn parse_collection_literal(&mut self, span: Span) -> Result<Expr, ParseError> {
        if self.match_kind(&TokenKind::RBracket) {
            return Ok(Expr::ArrayLiteral(Vec::new(), span));
        }
        if self.match_kind(&TokenKind::Colon) {
            self.consume(&TokenKind::RBracket, "expected ']' after empty map literal")?;
            return Ok(Expr::MapLiteral(Vec::new(), span));
        }
        let first = self.parse_expression()?;
        if self.match_kind(&TokenKind::Colon) {
            let mut entries = Vec::new();
            let first_value = self.parse_expression()?;
            entries.push((first, first_value));
            while self.match_kind(&TokenKind::Comma) {
                if self.check(&TokenKind::RBracket) {
                    break;
                }
                let key = self.parse_expression()?;
                self.consume(&TokenKind::Colon, "expected ':' between map key and value")?;
                let value = self.parse_expression()?;
                entries.push((key, value));
            }
            self.consume(&TokenKind::RBracket, "expected ']' after map literal")?;
            Ok(Expr::MapLiteral(entries, span))
        } else {
            let mut items = vec![first];
            while self.match_kind(&TokenKind::Comma) {
                if self.check(&TokenKind::RBracket) {
                    break;
                }
                items.push(self.parse_expression()?);
            }
            self.consume(&TokenKind::RBracket, "expected ']' after list literal")?;
            Ok(Expr::ArrayLiteral(items, span))
        }
    }

    fn match_binary(&mut self, kinds: &[TokenKind]) -> Option<BinaryOp> {
        for k in kinds {
            if self.check(k) {
                let tok = self.advance().clone();
                return Some(match tok.kind {
                    TokenKind::Plus => BinaryOp::Add,
                    TokenKind::Minus => BinaryOp::Sub,
                    TokenKind::Star => BinaryOp::Mul,
                    TokenKind::Slash => BinaryOp::Div,
                    TokenKind::Percent => BinaryOp::Mod,
                    TokenKind::PlusPercent => BinaryOp::AddWrap,
                    TokenKind::MinusPercent => BinaryOp::SubWrap,
                    TokenKind::StarPercent => BinaryOp::MulWrap,
                    TokenKind::EqEq => BinaryOp::Eq,
                    TokenKind::BangEq => BinaryOp::Neq,
                    TokenKind::Lt => BinaryOp::Lt,
                    TokenKind::Lte => BinaryOp::Lte,
                    TokenKind::Gt => BinaryOp::Gt,
                    TokenKind::Gte => BinaryOp::Gte,
                    _ => return None,
                });
            }
        }
        None
    }

    fn can_start_expr(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Int
                | TokenKind::Float
                | TokenKind::Char
                | TokenKind::True
                | TokenKind::False
                | TokenKind::Nil
                | TokenKind::String
                | TokenKind::InterpolatedString
                | TokenKind::Ident
                | TokenKind::SelfKw
                | TokenKind::Super
                | TokenKind::LParen
                | TokenKind::LBracket
                | TokenKind::LBrace
                | TokenKind::Bang
                | TokenKind::Minus
                | TokenKind::IntType
                | TokenKind::Int8Type
                | TokenKind::Int16Type
                | TokenKind::Int32Type
                | TokenKind::Int64Type
                | TokenKind::UIntType
                | TokenKind::UInt8Type
                | TokenKind::UInt16Type
                | TokenKind::UInt32Type
                | TokenKind::UInt64Type
                | TokenKind::DoubleType
                | TokenKind::FloatType
                | TokenKind::CharType
                | TokenKind::BoolType
                | TokenKind::StringType
        )
    }

    fn consume(&mut self, kind: &TokenKind, msg: &str) -> Result<Token, ParseError> {
        if self.check(kind) {
            Ok(self.advance().clone())
        } else {
            Err(self.err_here(msg))
        }
    }

    fn consume_ident(&mut self, msg: &str) -> Result<Token, ParseError> {
        if self.check(&TokenKind::Ident) {
            Ok(self.advance().clone())
        } else {
            Err(self.err_here(msg))
        }
    }

    fn match_kind(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn check(&self, kind: &TokenKind) -> bool {
        &self.peek().kind == kind
    }
    fn check_at(&self, offset: usize, kind: &TokenKind) -> bool {
        &self.peek_at(offset).kind == kind
    }
    fn advance(&mut self) -> &Token {
        if !self.is_at_end() {
            self.pos += 1;
        }
        self.previous()
    }
    fn is_at_end(&self) -> bool {
        self.peek().kind == TokenKind::Eof
    }
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn peek_at(&self, offset: usize) -> &Token {
        self.tokens
            .get(self.pos + offset)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }
    fn previous(&self) -> &Token {
        &self.tokens[self.pos - 1]
    }

    fn err_here(&self, msg: &str) -> ParseError {
        self.err_at(self.peek(), msg)
    }
    fn err_at(&self, tok: &Token, msg: &str) -> ParseError {
        ParseError {
            message: msg.into(),
            line: tok.line,
            col: tok.col,
        }
    }
}

fn span_of(tok: &Token) -> Span {
    Span::new(tok.start, tok.end, tok.line, tok.col)
}

fn type_keyword_name(kind: &TokenKind) -> Option<&'static str> {
    match kind {
        TokenKind::IntType => Some("Int"),
        TokenKind::Int8Type => Some("Int8"),
        TokenKind::Int16Type => Some("Int16"),
        TokenKind::Int32Type => Some("Int32"),
        TokenKind::Int64Type => Some("Int64"),
        TokenKind::UIntType => Some("UInt"),
        TokenKind::UInt8Type => Some("UInt8"),
        TokenKind::UInt16Type => Some("UInt16"),
        TokenKind::UInt32Type => Some("UInt32"),
        TokenKind::UInt64Type => Some("UInt64"),
        TokenKind::DoubleType => Some("Double"),
        TokenKind::FloatType => Some("Float"),
        TokenKind::CharType => Some("Char"),
        TokenKind::BoolType => Some("Bool"),
        TokenKind::StringType => Some("String"),
        _ => None,
    }
}
