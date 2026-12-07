use openmars_scene::asset_material::MaterialDocument;
#[test]
fn prepared_materials_validate_uv_transform_and_reject_lost_features() {
    let read = |value| serde_json::from_value::<MaterialDocument>(value).unwrap();
    let doc = read(
        serde_json::json!({"version":1,"material":{"pbrMetallicRoughness":{"baseColorTexture":{"texture":{"image":"textures/kit/a","sampler":{}},"extensions":{"KHR_texture_transform":{"offset":[0.2,0.3],"scale":[2,2],"texCoord":1}}}}}}),
    );
    doc.validate().unwrap();
    let binding = doc.textures()[0].0;
    assert_eq!(binding.channel(), 1);
    assert_eq!(binding.uv_transform().unwrap(), [2., 2., 0., 0.2, 0.3]);
    let doc = read(
        serde_json::json!({"version":1,"material":{"extensions":{"KHR_materials_transmission":{"transmissionTexture":{}}}}}),
    );
    assert!(doc.validate().is_err());
    let doc = read(
        serde_json::json!({"version":1,"material":{"normalTexture":{"texture":{"image":"textures/kit/a","sampler":{}}},"pbrMetallicRoughness":{"baseColorTexture":{"texture":{"image":"textures/kit/a","sampler":{}},"extensions":{"KHR_texture_transform":{"scale":[2,2]}}}}}}),
    );
    assert!(doc.validate().is_err());
}
