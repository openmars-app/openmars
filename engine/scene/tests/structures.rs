use openmars_scene::tile_appearance::TileAppearanceRequest;
#[test]
fn all_authored_card_appearances_validate() {
    let cards: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../backend/assets/cards.json")).unwrap();
    let mut count = 0;
    for card in cards.as_array().unwrap() {
        if let Some(styles) = card
            .get("style")
            .and_then(|s| s.get("tiles"))
            .and_then(|s| s.as_object())
        {
            for (tile, request) in styles {
                let request: TileAppearanceRequest =
                    serde_json::from_value(request.clone()).unwrap();
                request
                    .validate()
                    .unwrap_or_else(|error| panic!("{} {tile}: {error}", card["name"]));
                count += 1;
            }
        }
    }
    assert!(count >= 20);
}
