mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{calm_server, join};
use rspigot_core::events::Inbound;

const BIOME: &str = r##"{"temperature":0.5,"downfall":0.4,"has_precipitation":true,"features":[[]],"carvers":[],"effects":{"water_color":"#3f76e4"},"attributes":{}}"##;

#[test]
fn a_datapack_biome_reaches_the_synced_registry_through_the_real_loader() {
    let root = std::env::temp_dir().join(format!("rspigot-biome-{}", std::process::id()));
    let write = |relative: &str, text: &str| {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "bio/pack.mcmeta",
        r#"{"pack":{"description":"b","pack_format":94}}"#,
    );
    write("bio/data/t/worldgen/biome/glade.json", BIOME);
    let source = Arc::new(rspigot_anvil::DirectoryDatapacks::new(&root));
    let mut server = calm_server().with_datapacks(source);
    server.start(Duration::from_secs(10));
    let _alice = join(&mut server, "Alice");
    server.deliver();
    let found = server.datapack_registry("minecraft:worldgen/biome");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "t:glade");
    write("bio/data/t/worldgen/biome/second.json", BIOME);
    server.handle(Inbound::Console("reload".to_owned()));
    server.deliver();
    assert_eq!(
        server.datapack_registry("minecraft:worldgen/biome").len(),
        2
    );
    std::fs::remove_dir_all(&root).unwrap();
}
