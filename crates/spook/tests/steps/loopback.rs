use cucumber::when;

use crate::World;

use super::host;

#[when(expr = "the operator passes {string} as --addr {word} {word}")]
async fn the_operator_passes_an_address_before_or_after_a_command(
    world: &mut World,
    addr: String,
    placement: String,
    command: String,
) {
    let pack = host::find_pack(world).to_path_buf();
    let addr_args = ["--addr", addr.as_str()];
    let command_args = [command.as_str()];
    let (leading_args, trailing_args): (&[&str], &[&str]) = match placement.as_str() {
        "after" => (&command_args, &addr_args),
        "before" => (&addr_args, &command_args),
        other => panic!("unknown placement {other}"),
    };
    host::run(world, &[leading_args, trailing_args].concat()).await;
    if world.code == Some(2) {
        let pack_args = [pack.to_str().unwrap()];
        host::run(world, &[leading_args, trailing_args, &pack_args].concat()).await;
    }
}
