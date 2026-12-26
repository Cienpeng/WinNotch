use super::*;

#[test]
fn parses_pdh_gpu_engine_instance_case_insensitively() {
    let parsed =
        parse_gpu_engine_instance("pid_4120_luid_0x00000000_0x0001A2b3_phys_0_eng_0_engtype_3D");
    assert_eq!(
        parsed,
        Some((AdapterLuid::new(0, 0x0001_A2B3), "3d".to_owned()))
    );

    let upper = parse_gpu_engine_instance(
        "PID_99_LUID_0XFFFFFFFF_0X00000010_PHYS_0_ENG_2_ENGTYPE_VideoDecode",
    );
    assert_eq!(
        upper,
        Some((AdapterLuid::new(-1, 0x10), "videodecode".to_owned()))
    );

    assert_eq!(parse_gpu_engine_instance("invalid_instance"), None);
    assert_eq!(
        parse_gpu_engine_instance("pid_1_luid_0x0_0x1_engtype_"),
        None
    );
}

#[test]
fn aggregates_like_task_manager_across_processes_engines_and_adapters() {
    let igpu = AdapterLuid::new(0, 0x1000);
    let dgpu = AdapterLuid::new(0, 0x2000);
    let mut physical = HashSet::new();
    physical.insert(igpu);
    physical.insert(dgpu);

    let samples = [
        // Software renderer / unknown adapter must be discarded
        ("pid_1_luid_0x00000000_0x9999_phys_0_eng_0_engtype_3D", 99.0),
        // Negative and non-finite samples must be discarded
        ("pid_2_luid_0x00000000_0x1000_phys_0_eng_0_engtype_3D", -5.0),
        (
            "pid_3_luid_0x00000000_0x1000_phys_0_eng_0_engtype_3D",
            f64::NAN,
        ),
        (
            "pid_4_luid_0x00000000_0x1000_phys_0_eng_0_engtype_3D",
            f64::INFINITY,
        ),
        // iGPU: 3D sums to 12.2 + 18.2 = 30.4, Copy = 5.0 -> adapter peak = 30.4
        (
            "pid_10_luid_0x00000000_0x1000_phys_0_eng_0_engtype_3D",
            12.2,
        ),
        (
            "pid_11_luid_0x00000000_0x1000_phys_0_eng_0_engtype_3D",
            18.2,
        ),
        (
            "pid_12_luid_0x00000000_0x1000_phys_0_eng_1_engtype_Copy",
            5.0,
        ),
        // dGPU: 3D = 20.0, VideoDecode = 40.4 + 25.2 = 65.6 -> adapter peak = 65.6
        (
            "pid_20_luid_0x00000000_0x2000_phys_0_eng_0_engtype_3D",
            20.0,
        ),
        (
            "pid_21_luid_0x00000000_0x2000_phys_0_eng_3_engtype_VideoDecode",
            40.4,
        ),
        (
            "pid_22_luid_0x00000000_0x2000_phys_0_eng_3_engtype_VideoDecode",
            25.2,
        ),
    ];

    assert_eq!(aggregate_gpu_utilization(&physical, samples), Some(66));
}

#[test]
fn clamps_to_100_and_handles_idle_or_no_adapters() {
    let mut physical = HashSet::new();
    assert_eq!(aggregate_gpu_utilization(&physical, []), None);

    let gpu = AdapterLuid::new(0, 0xABCD);
    physical.insert(gpu);
    // Physical GPU present but zero active process entries -> Some(0)
    assert_eq!(aggregate_gpu_utilization(&physical, []), Some(0));

    // Summed process values > 100% clamp to 100%
    let over = [
        ("pid_1_luid_0x00000000_0xABCD_phys_0_eng_0_engtype_3D", 65.0),
        ("pid_2_luid_0x00000000_0xABCD_phys_0_eng_0_engtype_3D", 55.0),
    ];
    assert_eq!(aggregate_gpu_utilization(&physical, over), Some(100));
}

#[test]
fn parses_utf16_pdh_gpu_engine_instance_inline() {
    let wide: Vec<u16> = "PID_42_LUID_0X00000000_0X0001A2b3_PHYS_0_ENG_0_ENGTYPE_VideoDecode"
        .encode_utf16()
        .collect();
    let (luid, key) = parse_gpu_engine_instance_utf16(&wide).expect("valid utf16 instance");
    assert_eq!(luid, AdapterLuid::new(0, 0x0001_A2B3));
    assert!(matches!(key, EngineTypeKey::Inline { .. }));
    assert_eq!(key.as_str(), "videodecode");

    let empty_eng: Vec<u16> = "pid_1_luid_0x0_0x1_engtype_   ".encode_utf16().collect();
    assert!(parse_gpu_engine_instance_utf16(&empty_eng).is_none());
}
