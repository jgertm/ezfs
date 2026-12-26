//! Where two aircraft are to each other, as a fighter pilot says it.

use glam::DVec3;
use sim::State;

/// The player as the enemy's pilot would tell of it. Angles are in rad and
/// distances in m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Situation {
    pub range: f64,
    /// How fast they come nearer, m/s.
    pub closure: f64,
    /// The player off the enemy's tail: 0 right behind it, pi right ahead.
    pub off_tail: f64,
    /// Between their two ways.
    pub crossing: f64,
    /// The enemy off the player's nose.
    pub off_nose: f64,
    /// The player over the enemy.
    pub above: f64,
    /// The player off the enemy's nose.
    pub threat: f64,
    /// m/s, over the ground.
    pub speed: f64,
    pub enemy_speed: f64,
}

impl Situation {
    pub fn of(player: &State, enemy: &State) -> Situation {
        let to = enemy.pos - player.pos;
        let range = to.length().max(1.0);
        let sight = to / range;
        Situation {
            range,
            closure: (player.vel - enemy.vel).dot(sight),
            off_tail: sight.angle_between(enemy.vel),
            crossing: player.vel.angle_between(enemy.vel),
            off_nose: (player.att * DVec3::X).angle_between(sight),
            above: -to.dot(player.pos.normalize()),
            threat: (enemy.att * DVec3::X).angle_between(-sight),
            speed: player.vel.length(),
            enemy_speed: enemy.vel.length(),
        }
    }
}
