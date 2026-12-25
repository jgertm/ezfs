//! The published figures of the CRJ-700 as flights: see
//! reference/performance.toml for the conditions.
use flightlab::fitting::Check;
use flightlab::reference::Reference;
use flightlab::transport;
use flightlab::KNOT;

pub fn checks(r: &Reference) -> Vec<Check> {
    let approach = r.table("approach").rows().map(|row| {
        let [weight, vref] = ["weight_kg", "vref_kias"].map(|c| row.get(c));
        Check::new(format!("VREF, flaps 45, {weight} kg"), "KIAS", vref, 0.03 * vref, true, move |ac, _| {
            Some(1.23 * transport::stall(&ac.loaded(weight, 0.0), 1.0) / KNOT)
        })
    });
    // The altitude and the speed of the cruise are not published.
    approach.chain(transport::cruise_checks(r, 0.10)).collect()
}
