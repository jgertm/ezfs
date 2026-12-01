//! Whether the Mac is fit to time now, without timing anything: its
//! conditions (power, Low Power Mode, heat, display, the user at it), as
//! `browser::mac` reads them before every timing, said on one line,
//! `mac conditions now: {json}`. It never fails for them: a check costs
//! a second of the Mac, where a timing sent to an unfit Mac is refused
//! (`bazelisk run //gallery:mac -- fit`; README, "The Mac worker").

#[test]
fn says_whether_the_mac_is_fit_to_time() {
    let conditions = browser::mac::Conditions::read().expect("the Mac's conditions");
    println!("mac conditions now: {}", conditions.json());
}
