#[cfg(target_arch = "aarch64")]
#[test]
fn aarch64_builds_enable_the_armv8_aes_instructions() {
    let enabled: &[&str] = &[
        #[cfg(aes_armv8)]
        "aes_armv8",
    ];
    assert_eq!(enabled, ["aes_armv8"]);
}
