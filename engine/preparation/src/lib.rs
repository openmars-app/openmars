//! The worker contains pure scene math only; it cannot allocate GPU resources.
use wasm_bindgen::prelude::*;
#[wasm_bindgen]
#[derive(Default)]
pub struct TerrainPreparer(openmars_scene::landscape::TerrainWorker);
#[wasm_bindgen]
impl TerrainPreparer {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn metadata(&self) -> String {
        self.0.metadata()
    }
    pub fn prepare(&mut self, input: &[u8]) -> Result<Vec<u8>, JsValue> {
        self.0.run(input).map_err(|e| JsValue::from_str(&e))
    }
}

#[wasm_bindgen]
pub struct LayoutPreparer(openmars_scene::asset_catalog::AssetCatalog);
#[wasm_bindgen]
impl LayoutPreparer {
    #[wasm_bindgen(constructor)]
    pub fn new(json: &str) -> Result<Self, JsValue> {
        let catalog: openmars_scene::asset_catalog::AssetCatalog =
            serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        catalog.validate().map_err(|e| JsValue::from_str(&e))?;
        Ok(Self(catalog))
    }
    pub fn prepare(&self, json: &str) -> Result<String, JsValue> {
        let jobs: std::collections::BTreeMap<String, openmars_scene::SceneTileVisual> =
            serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let mut results = std::collections::BTreeMap::new();
        for (id, visual) in jobs {
            let layout = openmars_scene::tile_layout::TileLayout::generate(
                &self.0,
                &visual.request,
                visual.seed,
                openmars_scene::asset_placement::PlacementArea {
                    inradius: 49.91 / self.0.metres_per_unit,
                    spacing: 3. / self.0.metres_per_unit,
                    clearance: 1. / self.0.metres_per_unit,
                },
            )
            .map_err(|e| JsValue::from_str(&e))?;
            results.insert(id, (visual, layout));
        }
        serde_json::to_string(&results).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}
