//! Roll keys, the faces a key rolls, an attempt, and the band its total lands in.

use crate::ecs::id::ActorId;
use crate::hash::compute_blake2s_256;
use crate::rules::context::Context;
use crate::rules::expr::{eval, Expr};
use crate::rules::gate;
use crate::Reason;

pub(crate) use spookery_protocol::Outcome;

/// `total` against `success_at`, with an optional lower band.
/// `total >= success_at` is success. `partial_at <= total < success_at` is partial.
/// Anything lower, and any binary roll, is a miss.
pub(crate) fn classify(total: i64, success_at: i64, partial_at: Option<i64>) -> Outcome {
    if total >= success_at {
        Outcome::Success
    } else if partial_at.is_some_and(|band| total >= band) {
        Outcome::Partial
    } else {
        Outcome::Miss
    }
}

/// One attempt's total, the bar it met or missed, and its band. The save does not store it, and
/// the journal keeps only the round's dice lines.
pub(crate) use spookery_protocol::Roll;

/// An `attempt:`, a rule's or a nested one: `total` against `success_at`, with an optional lower
/// `partial_at` band.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Attempt {
    pub total: Expr,
    pub success_at: Expr,
    pub partial_at: Option<Expr>,
}

impl Attempt {
    /// The total, the success bar, then the partial band.
    pub(crate) fn collect_exprs(&self) -> impl Iterator<Item = &Expr> {
        [&self.total, &self.success_at]
            .into_iter()
            .chain(&self.partial_at)
    }

    /// Evaluate `total`, then `success_at`, then `partial_at` on `dice`, each writing its own
    /// dice line, and classify the total.
    pub(crate) fn roll(
        &self,
        context: &Context,
        dice: &mut dyn eval::Dice,
    ) -> Result<Roll, Reason> {
        let total = eval::roll_number(context, &self.total, dice)?;
        let success_at = eval::roll_number(context, &self.success_at, dice)?;
        let partial_at = (self.partial_at.as_ref())
            .map(|expr| eval::roll_number(context, expr, dice))
            .transpose()?;
        Ok(Roll {
            total,
            success_at,
            outcome: classify(total, success_at, partial_at),
        })
    }
}

/// What the round did with a verb: the roll, or a refusal and its reason. Returned from the
/// engine's round to the host, which turns it into `attempt_outcome` and `refused` messages.
/// Neither the save nor the journal stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    Rolled {
        actor_id: ActorId,
        roll: Roll,
    },
    Refused {
        actor_id: ActorId,
        refusal: gate::Refusal,
    },
}

/// Identifies one roll: the rule, the actor it runs for, and the roll's index in that sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub struct Key {
    /// The save's dice seed.
    pub seed: String,
    pub round_index: u64,
    pub rule_id: String,
    /// The actor the rule runs for, or `None` for a change rule on a world change.
    pub subject_id: Option<ActorId>,
    pub index: u32,
}

impl Key {
    pub(crate) fn build_preimage(&self) -> String {
        let (seed, round, rule, index) = (&self.seed, self.round_index, &self.rule_id, self.index);
        match &self.subject_id {
            Some(subject) => format!("{seed}|{round}|{rule}|{subject}|{index}"),
            None => format!("{seed}|{round}|{rule}|{index}"),
        }
    }
}

/// The faces this key rolls from die `start` of its seed, without a stat or a band. A later
/// group in the same expression continues where the last one stopped.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn read_faces(key: &Key, start: usize, count: u32, sides: u32) -> Result<Vec<u32>, Reason> {
    let seed = compute_blake2s_256(key.build_preimage().as_bytes());
    let mut faces = Vec::with_capacity(count as usize);
    for n in 0..count {
        faces.push(read_face(&seed, start + n as usize, sides)?);
    }
    Ok(faces)
}

/// Die `n` reads 4 bytes from the roll seed. Past 8 dice, block `k` is `blake2s(seed || k)`.
fn read_face(seed: &[u8; 32], n: usize, sides: u32) -> Result<u32, Reason> {
    if sides == 0 {
        return Err(Reason::Schema);
    }
    let bytes = build_block_bytes(seed, n / 8);
    let start = (n % 8) * 4;
    let mut word = [0u8; 4];
    word.copy_from_slice(&bytes[start..start + 4]);
    Ok((u32::from_le_bytes(word) % sides) + 1)
}

fn build_block_bytes(seed: &[u8; 32], block: usize) -> [u8; 32] {
    if block == 0 {
        return *seed;
    }
    let mut preimage = Vec::with_capacity(36);
    preimage.extend_from_slice(seed);
    preimage.extend_from_slice(&(block as u32).to_le_bytes());
    compute_blake2s_256(&preimage)
}

#[cfg(test)]
mod tests {
    use super::{classify, read_face, Outcome};

    fn build_seed(words: &[u32]) -> [u8; 32] {
        let mut seed = [0u8; 32];
        for (index, word) in words.iter().enumerate() {
            let start = index * 4;
            seed[start..start + 4].copy_from_slice(&word.to_le_bytes());
        }
        seed
    }

    #[test]
    fn a_word_maps_to_a_face() {
        let seed = build_seed(&[5, 0]);
        assert_eq!(read_face(&seed, 0, 6).unwrap(), 6);
        assert_eq!(read_face(&seed, 1, 6).unwrap(), 1);
    }

    #[test]
    fn ten_dice_read_past_the_first_block() {
        let seed = build_seed(&[0]);
        let face = read_face(&seed, 9, 6).unwrap();
        assert!((1..=6).contains(&face));
    }

    #[test]
    fn classification_meets_every_bar() {
        let success = Outcome::Success;
        let partial = Outcome::Partial;
        let miss = Outcome::Miss;
        let cases = [
            (10, 10, None, success),
            (9, 10, None, miss),
            (11, 10, None, success),
            (10, 10, Some(7), success),
            (9, 10, Some(7), partial),
            (7, 10, Some(7), partial),
            (6, 10, Some(7), miss),
            (11, 10, Some(7), success),
            (0, 0, None, success),
            (0, 0, Some(-1), success),
            (-1, 0, Some(-1), partial),
            (-2, 0, Some(-1), miss),
        ];
        for (total, success_at, partial_at, expected) in cases {
            assert_eq!(
                classify(total, success_at, partial_at),
                expected,
                "{total} vs {success_at} band {partial_at:?}"
            );
        }
    }
}
