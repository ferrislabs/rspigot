mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Link, Player, calm_server, join};
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::ports::{
    DatapackError, DatapackSource, PackContents, PackExtras, PackFile, PackMeta, PackRegistryFile,
};
use rspigot_core::server::Server;
use rspigot_domain::Identifier;

struct Packs(Mutex<(Vec<PackContents>, Vec<PackExtras>)>);

impl DatapackSource for Packs {
    fn read_packs(&self) -> Result<Vec<PackContents>, DatapackError> {
        Ok(self.0.lock().expect("packs").0.clone())
    }

    fn read_extras(&self) -> Result<Vec<PackExtras>, DatapackError> {
        Ok(self.0.lock().expect("packs").1.clone())
    }
}

fn instance(id: &str, text: &str) -> PackRegistryFile {
    PackRegistryFile {
        registry: "test_instance".to_owned(),
        file: PackFile {
            id: Identifier::parse(id).expect("id"),
            text: text.to_owned(),
        },
    }
}

fn started() -> (Server<Link>, Player) {
    let pack = (
        vec![PackContents {
            name: "main".to_owned(),
            meta: PackMeta::default(),
            ..PackContents::default()
        }],
        vec![PackExtras {
            name: "main".to_owned(),
            registries: vec![
                instance(
                    "ns:t",
                    r#"{"type":"minecraft:function","function":"minecraft:always_pass","environment":"minecraft:default","max_ticks":10,"structure":"ns:s"}"#,
                ),
                instance(
                    "ns:b",
                    r#"{"type":"minecraft:block_based","environment":"minecraft:default","max_ticks":10,"structure":"ns:s"}"#,
                ),
                instance(
                    "ns:unknown",
                    r#"{"type":"minecraft:function","function":"ns:nothing","environment":"minecraft:default","max_ticks":10,"structure":"ns:s"}"#,
                ),
            ],
            ..PackExtras::default()
        }],
    );
    let mut server = calm_server().with_datapacks(Arc::new(Packs(Mutex::new(pack))));
    server.start(Duration::from_secs(10));
    let alice = join(&mut server, "Alice");
    server.deliver();
    server.handle(Inbound::Console("op Alice".to_owned()));
    server.deliver();
    alice.link.take();
    (server, alice)
}

fn run(server: &mut Server<Link>, alice: &Player, line: &str) -> (CommandOutcome, Vec<String>) {
    let outcome = execute(server, CommandSender::Player(alice.id), line);
    server.deliver();
    let says = alice
        .link
        .take()
        .iter()
        .filter_map(|event| match event {
            ClientEvent::SystemChat { message, .. } => Some(message.plain_text()),
            _ => None,
        })
        .collect();
    (outcome, says)
}

#[test]
fn test_run_executes_a_datapack_function_instance() {
    let (mut server, alice) = started();
    let (outcome, says) = run(&mut server, &alice, "test run ns:t");
    assert_eq!(outcome, CommandOutcome::Success);
    assert_eq!(
        says,
        [
            "commands.test.run.running 1",
            "commands.test.summary 1",
            "commands.test.summary.all_required_passed"
        ]
    );
}

#[test]
fn test_run_refuses_a_block_based_datapack_instance() {
    let (mut server, alice) = started();
    let (outcome, says) = run(&mut server, &alice, "test run ns:b");
    assert_eq!(outcome, CommandOutcome::Failure);
    assert!(says[0].starts_with("commands.test.error.structure_not_found"));
}

#[test]
fn test_run_refuses_a_function_instance_naming_an_unknown_test_function() {
    let (mut server, alice) = started();
    let (outcome, says) = run(&mut server, &alice, "test run ns:unknown");
    assert_eq!(outcome, CommandOutcome::Failure);
    assert!(says[0].starts_with("commands.test.error.structure_not_found"));
}
