//! Спайк: Creator PCZT под branch NU7 (v6 + Ironwood), placeholder anchor, build().
use pczt::roles::creator::Creator;

fn main() {
    let pczt = Creator::new(0x7719_0AD9, 3_700_000, 133, None, None)
        .unwrap()
        .with_ironwood_anchor([7u8; 32])
        .unwrap()
        .build()
        .unwrap();
    println!(
        "PCZT built, сериализация {} байт",
        pczt.serialize_with_version().unwrap().1.len()
    );
}
