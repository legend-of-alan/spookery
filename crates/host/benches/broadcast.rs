//! The broadcast bench: `cargo bench -p spookery-host --bench broadcast`. It times one round on the
//! docks test pack and the messages it queues for 3 players and a GM, with every player's verb in
//! each round, NPCs on scored habits beside the players and the journal on disk.

use std::fs;
use std::time::{Duration, Instant};

use spookery_engine::testing;
use spookery_host::testing::FullHost;

/// Enough rounds for the 95th percentile to include the ones that commit a checkpoint.
const ROUND_COUNT: usize = 1000;

/// The verb each player queues, which rolls dice.
const VERB_ID: &str = "exert";

/// Two habits that tie, so each NPC beside a player leaves a choice open every tick it is free.
const SCORED_HABITS: &str = "  - id: sweep
    when: habit
    factors: [{ weight: self.vigor }]
    do: []
  - id: count
    when: habit
    factors: [{ weight: self.vigor }]
    do: [flag: { of: self, id: counted, value: true }]
";

fn main() {
    let pack_dir = testing::copy_pack("docks", "broadcast-bench");
    for actor_id in ["aldric", "bram", "briar", "mira"] {
        testing::replace_habits(&pack_dir, actor_id, SCORED_HABITS);
    }
    let mut full_host = FullHost::new(testing::resume(&pack_dir));
    full_host.take_messages();
    let (mut round_times, mut notify_times, mut total_times) = (Vec::new(), Vec::new(), Vec::new());
    for round_number in 1..=ROUND_COUNT {
        full_host.queue_for_players(VERB_ID);
        full_host.take_messages();
        let start = Instant::now();
        let output = (full_host.run_round())
            .unwrap_or_else(|reason| panic!("round {round_number}: {reason}"))
            .unwrap_or_else(|| panic!("round {round_number} changed nothing"));
        let round_time = start.elapsed();
        full_host.notify_after_round(&output);
        let total_time = start.elapsed();
        round_times.push(round_time);
        notify_times.push(total_time - round_time);
        total_times.push(total_time);
        for messages in full_host.take_messages() {
            let is_round = |message: &String| message.contains(r#""kind":"round""#);
            assert!(
                messages.iter().any(is_round),
                "round {round_number}: {messages:?}"
            );
        }
    }
    drop(full_host);
    fs::remove_dir_all(&pack_dir).expect("the copied pack is removed");
    println!("{ROUND_COUNT} rounds, 3 players and a GM (µs)");
    println!("{:<16}{:>10}{:>10}{:>10}", "", "median", "p95", "max");
    print_times("round", round_times);
    print_times("notify", notify_times);
    print_times("round + notify", total_times);
}

/// Print the median, the 95th percentile and the longest of `times`, in microseconds.
fn print_times(label: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let [median, p95, max] = [times.len() / 2, times.len() * 95 / 100, times.len() - 1]
        .map(|index| times[index].as_micros());
    println!("{label:<16}{median:>10}{p95:>10}{max:>10}");
}
