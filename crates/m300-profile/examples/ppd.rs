//! Prints the PPD for the built-in profiles: `cargo run -p m300-profile --example ppd`.

fn main() {
    let filter = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "pdftom300".to_owned());
    print!(
        "{}",
        m300_profile::ppd::generate(&m300_profile::ProfileSet::defaults(), &filter)
    );
}
