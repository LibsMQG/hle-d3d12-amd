//! The order the title's recording threads take its parallel render phases
//! in, and two phases cut in parts (`apps/hle` `subrender_order`): every
//! offset in the image that code reads, by build. A build without a table
//! here gets none of it.
//!
//! The title queues a wave of render phases in a ring of 128 slots and wakes
//! its recording threads, which take them from the head under one lock.
//! Each offset below is checked byte for byte before anything is written;
//! a group whose bytes differ is not placed at all.

/// A direct call (`E8` and a 32-bit displacement) at `rva`, as `old`.
#[derive(Debug, Clone, Copy)]
pub struct CallSite {
    pub name: &'static str,
    pub rva: usize,
    pub old: [u8; 5],
}

/// Bytes that must be at `rva`.
#[derive(Debug, Clone, Copy)]
pub struct Bytes {
    pub name: &'static str,
    pub rva: usize,
    pub old: &'static [u8],
}

/// The phase-order table of one build.
#[derive(Debug)]
pub struct RenderOrder {
    /// `frame_run_render_phases`: the table is for the build whose
    /// recording-thread table names this function.
    pub run_phases: usize,
    /// The ring of phase records (`usize` each, 128) and its write index,
    /// read index and count (`u32` each).
    pub ring: usize,
    pub ring_write: usize,
    pub ring_read: usize,
    pub ring_count: usize,
    /// The queue's lock (takes the mutex) and the title's `SetEvent` wrapper.
    pub queue_lock: usize,
    pub set_event: usize,
    /// `subrender_exec_task(task, gctx, async)`: runs one phase.
    pub exec_task: usize,
    /// In `frame_run_render_phases`: the lock before the wave's flush, the
    /// wake of a recording thread; in the recording threads' loop: the lock
    /// before a thread takes the head, the call of `exec_task`.
    pub site_lock: CallSite,
    pub site_wake: CallSite,
    pub site_pick: CallSite,
    pub site_exec: CallSite,
    /// Gives a finished phase back to the title's free list; its entry, and
    /// the TLS store in it that ours does for the phases of ours.
    pub free_phase: usize,
    pub free_phase_entry: &'static [u8],
    pub free_phase_checks: &'static [Bytes],

    /// The lighting phase (phase 1): its record's function, the body it
    /// calls, its epilog, and where its parts start.
    pub lighting_phase: usize,
    pub lighting_body: usize,
    pub lighting_epilog: usize,
    /// Part A2 starts here (4 ways), Part B at the marker 0x49, Part C
    /// before `LockRT(1)`.
    pub lighting_a2_start: usize,
    pub lighting_b_start: usize,
    pub lighting_c_start: usize,
    /// The marker call (`0x369a50`) and the callees of two split sites.
    pub marker: usize,
    pub lighting_5120_callee: usize,
    pub lighting_63b4_callee: usize,
    pub lighting_49b_callee: usize,
    pub sites_light_2way: [CallSite; 5],
    pub sites_light_3way: [CallSite; 2],
    pub site_light_4way: CallSite,
    pub light_2way_checks: &'static [Bytes],
    /// Before the TLS-array load at the start of Part B.
    pub light_b_prefix: Bytes,
    pub light_3way_checks: &'static [Bytes],
    /// The per-thread bindings a split part makes before it starts in the
    /// middle of the body.
    pub bind_gbuffers: usize,
    pub bind_depth_srv: usize,
    pub bind_cbv_1: usize,
    pub bind_cbv_2: usize,
    pub bind_gi_cbv: usize,
    pub notify_cbv: usize,
    /// (variable id, constant buffer) of the two static constant buffers.
    pub static_cbvs: [(usize, usize); 2],

    /// Phase 11 (scene, water, SSR): record function, body, epilog, Part B's
    /// start, and the two marker sites.
    pub p11_phase: usize,
    pub p11_body: usize,
    pub p11_epilog: usize,
    pub p11_b_start: usize,
    pub sites_p11: [CallSite; 2],
    pub p11_checks: &'static [Bytes],
    pub set_viewport: usize,
    pub bind_g0: usize,
    /// The RT phase (78) function.
    pub rt_phase: usize,

    /// Starting weights in units of 0.1 ms, before the measured averages
    /// fill: (phase function, phase id or `u32::MAX` for any, weight). The
    /// first match counts.
    pub seeds: &'static [(usize, u32, u16)],
}

const fn site(name: &'static str, rva: usize, old: [u8; 5]) -> CallSite {
    CallSite { name, rva, old }
}

/// Build 1.0.2.1 (BLAKE3 `b99f876b…`).
pub static RENDER_ORDER_1_0_2_1: RenderOrder = RenderOrder {
    run_phases: 0x43C_38A0,
    ring: 0x9C3_BA30,
    ring_write: 0x9C3_BE48,
    ring_read: 0x9C3_BE4C,
    ring_count: 0x9C3_BE50,
    queue_lock: 0x4E9_B640,
    set_event: 0x5930,
    exec_task: 0x43C_4370,
    site_lock: site(
        "the wave's lock",
        0x43C_3B41,
        [0xE8, 0xFA, 0x7A, 0xAD, 0x00],
    ),
    site_wake: site(
        "a recording thread's wake",
        0x43C_407A,
        [0xE8, 0xB1, 0x18, 0xC4, 0xFB],
    ),
    site_pick: site(
        "a recording thread's lock",
        0x43C_42AC,
        [0xE8, 0x8F, 0x73, 0xAD, 0x00],
    ),
    site_exec: site("a phase's run", 0x43C_430F, [0xE8, 0x5C, 0x00, 0x00, 0x00]),
    free_phase: 0x4EA_5B20,
    free_phase_entry: &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20],
    free_phase_checks: &[
        Bytes {
            name: "the free list's entry",
            rva: 0x4EA_5B20,
            old: &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20],
        },
        // mov qword ptr [rax + 0x10e8], 0
        Bytes {
            name: "the free list's TLS store",
            rva: 0x4EA_5B43,
            old: &[
                0x48, 0xC7, 0x80, 0xE8, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
        },
    ],

    lighting_phase: 0x15B_4AA0,
    lighting_body: 0x15B_4AB0,
    lighting_epilog: 0x15B_6D84,
    lighting_a2_start: 0x15B_5120,
    lighting_b_start: 0x15B_5C3C,
    lighting_c_start: 0x15B_63AB,
    marker: 0x36_9A50,
    lighting_5120_callee: 0x50C_CB70,
    lighting_63b4_callee: 0x52D_22E0,
    lighting_49b_callee: 0x329_8510,
    sites_light_2way: [
        site("lighting 0x3f", 0x15B_4B71, [0xE8, 0xDA, 0x4E, 0xDB, 0xFE]),
        site("lighting 0x47", 0x15B_58AE, [0xE8, 0x9D, 0x41, 0xDB, 0xFE]),
        site("lighting 0x49", 0x15B_5C66, [0xE8, 0xE5, 0x3D, 0xDB, 0xFE]),
        site("lighting 0x49b", 0x15B_6207, [0xE8, 0x04, 0x23, 0xCE, 0x01]),
        site("lighting 0x4e", 0x15B_644A, [0xE8, 0x01, 0x36, 0xDB, 0xFE]),
    ],
    sites_light_3way: [
        site("lighting 0x48", 0x15B_5C14, [0xE8, 0x37, 0x3E, 0xDB, 0xFE]),
        site(
            "lighting 0x63b4",
            0x15B_63B4,
            [0xE8, 0x27, 0xBF, 0xD1, 0x03],
        ),
    ],
    site_light_4way: site(
        "lighting 0x5120",
        0x15B_5120,
        [0xE8, 0x4B, 0x7A, 0xB1, 0x03],
    ),
    light_2way_checks: &[
        Bytes {
            name: "the lighting body",
            rva: 0x15B_4AB0,
            old: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54],
        },
        Bytes {
            name: "the lighting epilog",
            rva: 0x15B_6D84,
            old: &[0xE8, 0xF7, 0x65, 0xA7, 0x00, 0xE8, 0xD2, 0xD3, 0xA4, 0x03],
        },
    ],
    // mov eax, [rip + 0x5852eea], then the TLS-array load
    light_b_prefix: Bytes {
        name: "lighting Part B's start",
        rva: 0x15B_5C3C,
        old: &[0x8B, 0x05, 0xEA, 0x2E, 0x85, 0x05],
    },
    light_3way_checks: &[Bytes {
        name: "lighting Part C's start",
        rva: 0x15B_63AB,
        old: &[0x49, 0x8B, 0x4D, 0x00, 0xBA, 0x01, 0x00, 0x00, 0x00],
    }],
    bind_gbuffers: 0x50D_0D10,
    bind_depth_srv: 0x50C_CB70,
    bind_cbv_1: 0x1D_9C50,
    bind_cbv_2: 0x1D_9CF0,
    bind_gi_cbv: 0x357_4440,
    notify_cbv: 0x4DA_8E20,
    static_cbvs: [(0x876_A790, 0x876_A750), (0x876_F2E0, 0x876_F2A0)],

    p11_phase: 0x125_8AD0,
    p11_body: 0x125_8AE0,
    p11_epilog: 0x125_9375,
    p11_b_start: 0x125_90B2,
    sites_p11: [
        site("phase 11 0x58", 0x125_8B62, [0xE8, 0xE9, 0x0E, 0x11, 0xFF]),
        site("phase 11 0x6d", 0x125_90BA, [0xE8, 0x91, 0x09, 0x11, 0xFF]),
    ],
    p11_checks: &[
        Bytes {
            name: "the phase 11 body",
            rva: 0x125_8AE0,
            old: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57],
        },
        Bytes {
            name: "phase 11 Part B's start",
            rva: 0x125_90B2,
            old: &[0x49, 0x8B, 0x0F, 0xBA, 0x6D, 0x00, 0x00, 0x00],
        },
        Bytes {
            name: "the phase 11 epilog",
            rva: 0x125_9375,
            old: &[0x48, 0x89, 0xF1, 0xBA, 0xCA, 0x33, 0x36, 0x2F],
        },
    ],
    set_viewport: 0x500_3EE0,
    bind_g0: 0x50C_C3C0,
    rt_phase: 0x93_CD10,

    seeds: &[
        (0x15B_4AA0, u32::MAX, 230), // 1 lighting
        (0x125_8AD0, u32::MAX, 100), // 11 scene, water, SSR
        (0xF0_8D20, u32::MAX, 95),   // 76
        (0x111_C540, 25, 92),
        (0x111_C540, 24, 62),
        (0x111_C540, u32::MAX, 37), // 23
        (0x93_CD10, u32::MAX, 79),  // 78 ray tracing
        (0xDC_0120, u32::MAX, 59),  // 69
        (0xFD_2D80, u32::MAX, 57),  // 67
        (0x47_DF60, 84, 55),
        (0x47_DF60, u32::MAX, 25),
        (0x4A_DB60, u32::MAX, 41),  // 15 post effects
        (0x135_3D40, u32::MAX, 36), // 65
        (0xD3_AC60, u32::MAX, 34),  // 36
        (0xC0_2530, u32::MAX, 30),  // 58
        (0x130_4DD0, u32::MAX, 28), // 14
        (0x11C_E190, u32::MAX, 25), // 74
        (0x107_CBB0, u32::MAX, 24), // 18
        (0x115_44B0, u32::MAX, 22), // 13
        (0x122_D9C0, u32::MAX, 20), // 42
        (0xD0_1B10, u32::MAX, 19),  // 81
        (0x65_7280, u32::MAX, 14),  // 21 paraboloid shadows
    ],
};

/// The seed weight (0.1 ms) of a phase function and id, 0 when none.
pub fn seed(table: &RenderOrder, fn_rva: usize, pid: u32) -> u16 {
    table
        .seeds
        .iter()
        .find(|&&(f, p, _)| f == fn_rva && (p == u32::MAX || p == pid))
        .map_or(0, |&(_, _, w)| w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_match_by_id_first_then_any() {
        let t = &RENDER_ORDER_1_0_2_1;
        assert_eq!(seed(t, 0x111_C540, 25), 92);
        assert_eq!(seed(t, 0x111_C540, 24), 62);
        assert_eq!(seed(t, 0x111_C540, 23), 37);
        assert_eq!(seed(t, 0x47_DF60, 84), 55);
        assert_eq!(seed(t, 0x47_DF60, 3), 25);
        assert_eq!(seed(t, 0x15B_4AA0, 1), 230);
        assert_eq!(seed(t, 0x1234, 1), 0);
    }

    #[test]
    fn every_site_is_a_direct_call() {
        let t = &RENDER_ORDER_1_0_2_1;
        let all = [
            t.site_lock,
            t.site_wake,
            t.site_pick,
            t.site_exec,
            t.site_light_4way,
        ]
        .into_iter()
        .chain(t.sites_light_2way)
        .chain(t.sites_light_3way)
        .chain(t.sites_p11);
        for s in all {
            assert_eq!(s.old[0], 0xE8, "{}", s.name);
        }
    }
}
