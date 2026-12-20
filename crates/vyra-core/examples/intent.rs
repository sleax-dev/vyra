fn main() {
    for q in std::env::args().skip(1) {
        println!(
            "{q:>40} → media {:?} | open {:?}",
            vyra_core::media::intent(&q).map(|(m, t)| (format!("{m:?}"), format!("{t:?}"))),
            vyra_core::launch::open_intent(&q)
        );
    }
}
