use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use velo_ast::Type;
use velo_hir::{TypedExternFn, TypedStruct};

use crate::CodegenError;

pub struct CBridge {
    records: HashMap<String, TypedStruct>,
    functions: HashMap<String, String>,
    pub source: String,
}

impl CBridge {
    pub fn new(records: &[TypedStruct], externs: &[TypedExternFn]) -> Result<Self, CodegenError> {
        let mut bridge = Self {
            records: records.iter().filter(|record| record.c_layout)
                .map(|record| (record.name.clone(), record.clone())).collect(),
            functions: HashMap::new(),
            source: String::new(),
        };
        let mut definitions = String::from("#include <stdint.h>\n");
        let mut emitted = HashSet::new();
        let mut active = HashSet::new();
        for record in records.iter().filter(|record| record.c_layout) {
            bridge.emit_record(record, &mut emitted, &mut active, &mut definitions)?;
        }
        for function in externs {
            if bridge.is_record(&function.return_type)
                || function.params.iter().any(|param| !param.inout && bridge.is_record(&param.ty))
            {
                bridge.emit_function(function, &mut definitions)?;
            }
        }
        if !bridge.functions.is_empty() {
            bridge.source = definitions;
        }
        Ok(bridge)
    }

    pub fn is_record(&self, ty: &Type) -> bool {
        matches!(ty, Type::Named(name, _) if self.records.contains_key(name))
    }

    pub fn name_for(&self, function: &str) -> Option<&str> {
        self.functions.get(function).map(String::as_str)
    }

    fn emit_record(
        &self,
        record: &TypedStruct,
        emitted: &mut HashSet<String>,
        active: &mut HashSet<String>,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        if emitted.contains(&record.name) {
            return Ok(());
        }
        if !active.insert(record.name.clone()) {
            return Err(CodegenError::Message(format!("C struct '{}' contains a recursive value field", record.name)));
        }
        for field in &record.fields {
            if let Type::Named(name, _) = &field.ty {
                if let Some(nested) = self.records.get(name) {
                    self.emit_record(nested, emitted, active, out)?;
                }
            }
        }
        writeln!(out, "typedef struct {{").unwrap();
        for (index, field) in record.fields.iter().enumerate() {
            writeln!(out, "    {} field_{index};", self.c_type(&field.ty)?).unwrap();
        }
        writeln!(out, "}} {};", record_name(&record.name)).unwrap();
        active.remove(&record.name);
        emitted.insert(record.name.clone());
        Ok(())
    }

    fn c_type(&self, ty: &Type) -> Result<String, CodegenError> {
        if let Some((bits, signed)) = ty.integer_info() {
            let prefix = if signed { "int" } else { "uint" };
            return Ok(format!("{prefix}{bits}_t"));
        }
        let scalar = match ty {
            Type::Void => "void",
            Type::Bool => "_Bool",
            Type::Character => "uint32_t",
            Type::Float => "float",
            Type::Double => "double",
            Type::Ptr | Type::Pointer(_) | Type::CFunction(..) => "void *",
            Type::Named(name, _) if self.records.contains_key(name) => return Ok(record_name(name)),
            _ => return Err(CodegenError::Message(format!("'{ty}' has no C struct ABI representation"))),
        };
        Ok(scalar.into())
    }

    fn emit_function(&mut self, function: &TypedExternFn, out: &mut String) -> Result<(), CodegenError> {
        let target = format!("velo_target_{}", self.functions.len());
        let ret = self.c_type(&function.return_type)?;
        let mut c_params = Vec::new();
        let mut bridge_params = Vec::new();
        let mut args = Vec::new();
        let returns_value = function.return_type != Type::Void;
        if returns_value {
            bridge_params.push(format!("{ret} *result"));
        }
        for (index, param) in function.params.iter().enumerate() {
            let ty = self.c_type(&param.ty)?;
            if param.inout {
                c_params.push(format!("{ty} *"));
                bridge_params.push(format!("{ty} *arg_{index}"));
                args.push(format!("arg_{index}"));
            } else {
                c_params.push(ty.clone());
                bridge_params.push(format!("{ty} *arg_{index}"));
                args.push(format!("*arg_{index}"));
            }
        }
        let c_params = if c_params.is_empty() { "void".into() } else { c_params.join(", ") };
        let bridge_params = if bridge_params.is_empty() { "void".into() } else { bridge_params.join(", ") };
        let signature = format!("{}:{ret}({c_params})", function.name);
        let bridge = format!("__velo_ffi_call_{}", encode(&signature));
        let save = if returns_value { "*result = " } else { "" };
        writeln!(out, "extern {ret} {target}({c_params}) __asm__(\"{}\");", function.name).unwrap();
        writeln!(out, "__attribute__((weak, visibility(\"hidden\"))) void {bridge}({bridge_params}) {{").unwrap();
        writeln!(out, "    {save}{target}({});\n}}", args.join(", ")).unwrap();
        self.functions.insert(function.name.clone(), bridge);
        Ok(())
    }
}

fn record_name(name: &str) -> String {
    format!("velo_c_record_{}", encode(name))
}

fn encode(name: &str) -> String {
    name.bytes().map(|byte| format!("{byte:02x}")).collect()
}
