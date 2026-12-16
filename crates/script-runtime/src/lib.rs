use project_schema::AppError;
use rhai::{Engine, Scope, AST};
use std::{cell::RefCell, collections::HashMap};

struct Sandbox {
    engine: Engine,
    cache: HashMap<String, AST>,
}
impl Sandbox {
    fn new() -> Self {
        let mut engine = Engine::new();
        engine
            .set_max_operations(256)
            .set_max_expr_depths(24)
            .set_max_string_size(128);
        for name in [
            "eval",
            "print",
            "debug",
            "while",
            "loop",
            "for",
            "import",
            "export",
            "Fn",
            "call",
            "curry",
            "random",
            "**",
            "to_string",
        ] {
            engine.disable_symbol(name);
        }
        Self {
            engine,
            cache: HashMap::new(),
        }
    }
}
thread_local! { static VM: RefCell<Sandbox> = RefCell::new(Sandbox::new()); }

pub fn evaluate(code: &str, signal: f32, beat: f32, time: f32) -> Result<f32, AppError> {
    if code.len() > 512 || code.contains(['{', '}', '"', '\'', '`', ';']) {
        return Err(AppError::validation(
            "Only numeric Rhai expressions up to 512 bytes",
        ));
    }
    VM.with(|vm| {
        let mut vm = vm.borrow_mut();
        let Sandbox { engine, cache } = &mut *vm;
        if cache.len() >= 128 {
            cache.clear()
        }
        let ast = match cache.entry(code.to_owned()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(
                engine
                    .compile_expression(code)
                    .map_err(|e| AppError::new("rhai", e.to_string()))?,
            ),
        };
        let mut scope = Scope::new();
        scope
            .push_constant("signal", signal as f64)
            .push_constant("beat", beat as f64)
            .push_constant("time", time as f64);
        let value = engine
            .eval_ast_with_scope::<rhai::Dynamic>(&mut scope, ast)
            .map_err(|e| AppError::new("rhai", e.to_string()))?;
        let x = value
            .as_float()
            .or_else(|_| value.as_int().map(|x| x as f64))
            .map_err(|_| AppError::validation("Numeric expression required"))?
            as f32;
        if x.is_finite() {
            Ok(x)
        } else {
            Err(AppError::validation("Non-finite result"))
        }
    })
}
pub fn validate_shader(source: &str) -> Result<(), AppError> {
    use naga::valid::*;
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|e| AppError::new("wgsl", e.emit_to_string(source)))?;
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .map_err(|e| AppError::new("wgsl", e.emit_to_string(source)))?;
    if !module
        .entry_points
        .iter()
        .any(|e| e.name == "fs_main" && e.stage == naga::ShaderStage::Fragment)
    {
        return Err(AppError::validation("Missing fragment fs_main"));
    }
    Ok(())
}
#[test]
fn sandbox() {
    assert_eq!(evaluate("signal + beat * 0.5", 0.25, 1., 0.), Ok(0.75));
    for bad in [
        "eval(1)",
        "loop {}",
        "print(1)",
        "1.0/0.0",
        "unknown",
        "2 ** 99999",
    ] {
        assert!(evaluate(bad, 0., 0., 0.).is_err(), "{bad}")
    }
    assert!(validate_shader("fn (").is_err());
}
