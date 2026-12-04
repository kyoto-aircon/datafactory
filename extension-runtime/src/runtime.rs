use crate::ExtensionError;
use wasmtime::component::{Component, Linker};
use wasmtime::{Engine, Store};
use wasmtime_wasi::{ResourceTable, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

wasmtime::component::bindgen!({
    inline: r#"
        package datafactory:extensions@0.1.0;

        interface language {
            target: func() -> string;
            compile: func(graph-json: string) -> result<string, string>;
        }

        world extension {
            export language;
        }
    "#,
});

struct Ctx {
    ctx: WasiCtx,
    table: ResourceTable,
}

impl WasiView for Ctx {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.ctx,
            table: &mut self.table,
        }
    }
}

pub fn run_language_component(
    wasm: &[u8],
    graph_json: &str,
) -> Result<(String, String), ExtensionError> {
    let engine = Engine::default();
    let component =
        Component::new(&engine, wasm).map_err(|e| ExtensionError::Wasm(e.to_string()))?;
    let mut linker = Linker::new(&engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)
        .map_err(|e| ExtensionError::Wasm(e.to_string()))?;
    let ctx = WasiCtxBuilder::new().build();
    let mut store = Store::new(
        &engine,
        Ctx {
            ctx,
            table: ResourceTable::new(),
        },
    );
    let ext = Extension::instantiate(&mut store, &component, &linker)
        .map_err(|e| ExtensionError::Wasm(e.to_string()))?;
    let lang = ext.datafactory_extensions_language();
    let target = lang
        .call_target(&mut store)
        .map_err(|e| ExtensionError::Wasm(e.to_string()))?;
    let result = lang
        .call_compile(&mut store, graph_json)
        .map_err(|e| ExtensionError::Wasm(e.to_string()))?;
    match result {
        Ok(code) => Ok((target, code)),
        Err(e) => Err(ExtensionError::Run(target, e)),
    }
}
