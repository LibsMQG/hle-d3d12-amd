//! Loops whose trip count the program fixes (`HLE_LOOP_TRIPS=1`, `super::super::loop_trips`).
//!
//! A loop is cut at its stage's iteration cap (`Lower::loop_cap`): 128 iterations a pixel
//! program, 256 a vertex or mesh one, 4,096 a compute one. The cap is there for loops whose count
//! comes from data the host may not have yet, which can run for billions of iterations and hang
//! the card. A loop whose counter enters as a constant, comes back as itself plus constants and
//! leaves on a compare with a constant cannot run away: it gets its own trip count, up to
//! [`TRIP_CEILING`], when that is above the cap.
//!
//! What it fixes here: the title's three programs that fill its environment-BRDF tables
//! (`a467d848ace5810d`: loops of 256, 256 and 512; `8992ac65c3b6b5eb`: 256 and 256;
//! `f9b6e2728e0628b0`: 256) were cut at 128 in their first loop, so every pixel was discarded and
//! the tables were never written. Of all the title's programs, a census of their constant-trip
//! loops found no other one past its cap.

use std::collections::HashMap;

use crate::gfx10::{Fields, Operand};
use crate::ir::{Exit, Inst, Program, Reg, VCC, Value};

/// The most iterations a loop of fixed trip count runs past its stage's cap; one that runs
/// longer keeps the cap.
pub(super) const TRIP_CEILING: u32 = 1 << 16;

/// Where each value is written: the block and the instruction, or the block of a phi (`None`).
type Defs = HashMap<Value, (usize, Option<usize>)>;

fn defs(p: &Program) -> Defs {
    let mut d = Defs::new();
    for (b, block) in p.blocks.iter().enumerate() {
        for phi in &block.phis {
            d.insert(phi.value, (b, None));
        }
        for (i, inst) in block.insts.iter().enumerate() {
            for &(_, v) in &inst.writes {
                d.insert(v, (b, Some(i)));
            }
        }
    }
    d
}

impl super::Lower<'_> {
    /// Fills `trips` for each loop header whose trip count the program fixes, with
    /// `HLE_LOOP_TRIPS=1` (off: nothing, every loop keeps its stage's cap). Runs once the
    /// headers' counters are made, before any block is lowered.
    pub(super) fn find_trips(&mut self) {
        let p = self.x.p;
        let mut headers: Vec<usize> = self.counters.keys().copied().collect();
        headers.sort_unstable();
        if super::super::loop_trips() && !headers.is_empty() {
            let defs = defs(p);
            for &h in &headers {
                // The lowered predecessors: a back edge comes from at or after the header in the
                // order, an entry from before it.
                let (back, entries): (Vec<usize>, Vec<usize>) = p.blocks[h]
                    .preds
                    .iter()
                    .copied()
                    .filter(|&q| self.block[q].is_some())
                    .partition(|&q| self.rpo[h] <= self.rpo[q]);
                if let [latch] = back[..]
                    && let Some(n) = constant_trip(p, &defs, h, latch, &entries)
                {
                    self.trips.insert(h, n);
                }
            }
        }
        #[cfg(test)]
        {
            self.loop_caps = headers.iter().map(|&h| self.loop_cap(h)).collect();
        }
    }
}

/// The iterations loop `h` runs per entry, where the program fixes them. Covered: one back edge,
/// from `latch`, an `s_cbranch_scc0`/`scc1` on a 32-bit `s_cmp_*`/`s_cmpk_*` of an SGPR counter
/// with a constant; the counter a phi of `h` that enters as the same constant from every other
/// lowered predecessor (`entries`) and comes back from `latch` as itself plus a constant, through
/// `s_add`/`s_sub` (`_i32`, `_u32`) and `s_addk_i32` of constants, in any SGPRs on the way.
/// Constants are inline integers, literals, SOPK immediates and SGPRs that an `s_mov_b32` or
/// `s_movk_i32` of one wrote. The count is found by running the counter, at most
/// [`TRIP_CEILING`] times. Anything else (a counter in a VGPR, a start or bound read from memory
/// or user data, more back edges) gives `None`: the loop keeps its cap.
fn constant_trip(
    p: &Program,
    defs: &Defs,
    h: usize,
    latch: usize,
    entries: &[usize],
) -> Option<u32> {
    let Exit::Branch { taken, not_taken } = p.blocks[latch].exit else {
        return None;
    };
    if (taken == h) == (not_taken == h) {
        return None;
    }
    let branch = p.blocks[latch].insts.last()?;
    let on_set = match branch.name() {
        "s_cbranch_scc1" => true,
        "s_cbranch_scc0" => false,
        _ => return None,
    };
    // Whether the loop goes round again when the compare leaves SCC `scc`.
    let again = |scc: bool| {
        if scc == on_set {
            taken == h
        } else {
            not_taken == h
        }
    };
    let cmp = def_inst(p, defs, branch.read(Reg::Scc)?)?;
    let name = cmp.name();
    let (op, counter, bound) = if let Some(op) = name.strip_prefix("s_cmpk_") {
        let Fields::Sop {
            src,
            imm: Some(imm),
            ..
        } = &cmp.fields
        else {
            return None;
        };
        let bound = if op.ends_with("_i32") {
            i32::from(*imm as i16) as u32
        } else {
            u32::from(*imm)
        };
        (op, scalar(cmp, src.first()?)?, bound)
    } else {
        let op = name.strip_prefix("s_cmp_")?;
        let Fields::Sop { src, .. } = &cmp.fields else {
            return None;
        };
        let (a, b) = (src.first()?, src.get(1)?);
        match (constant(p, defs, cmp, a), constant(p, defs, cmp, b)) {
            (None, Some(k)) => (op, scalar(cmp, a)?, k),
            // A constant first compares the other way round: `k > x` is `x < k`.
            (Some(k), None) => (swapped(op)?, scalar(cmp, b)?, k),
            _ => return None,
        }
    };
    let signed = op.ends_with("_i32");
    if !signed && !op.ends_with("_u32") {
        return None;
    }
    let holds = |x: u32| -> Option<bool> {
        let (sx, sk) = (x as i32, bound as i32);
        Some(match &op[..2] {
            "eq" => x == bound,
            "lg" => x != bound,
            "gt" if signed => sx > sk,
            "ge" if signed => sx >= sk,
            "lt" if signed => sx < sk,
            "le" if signed => sx <= sk,
            "gt" => x > bound,
            "ge" => x >= bound,
            "lt" => x < bound,
            "le" => x <= bound,
            _ => return None,
        })
    };
    // What is compared: the counter's phi plus what the body added to it before the compare.
    let (phi, tested) = offset(p, defs, counter)?;
    let (at, None) = defs.get(&phi).copied()? else {
        return None;
    };
    if at != h {
        return None;
    }
    let ph = p.blocks[h].phis.iter().find(|f| f.value == phi)?;
    if !matches!(ph.reg, Reg::S(c) if c < VCC) {
        return None;
    }
    let (mut start, mut step) = (None, None);
    for (&q, &arg) in p.blocks[h].preds.iter().zip(&ph.args) {
        if q == latch {
            let (from, k) = offset(p, defs, arg)?;
            if from != phi || k == 0 {
                return None;
            }
            step = Some(k);
        } else if entries.contains(&q) {
            let k = value_constant(p, defs, arg)?;
            if start.is_some_and(|s| s != k) {
                return None;
            }
            start = Some(k);
        }
    }
    let (mut x, step) = (start?, step?);
    for n in 1..=TRIP_CEILING {
        if !again(holds(x.wrapping_add(tested))?) {
            return Some(n);
        }
        x = x.wrapping_add(step);
    }
    None
}

fn def_inst<'p>(p: &'p Program, defs: &Defs, v: Value) -> Option<&'p Inst> {
    let (b, Some(i)) = defs.get(&v).copied()? else {
        return None;
    };
    p.blocks[b].insts.get(i)
}

/// The value a one-dword SGPR operand holds where `inst` reads it.
fn scalar(inst: &Inst, o: &Operand) -> Option<Value> {
    match *o {
        Operand::Scalar { code, dwords: 1 } if code < VCC => inst.read(Reg::S(code)),
        _ => None,
    }
}

/// A compare with its operands swapped: `k < x` is `x > k`.
fn swapped(op: &str) -> Option<&'static str> {
    Some(match op {
        "eq_i32" => "eq_i32",
        "eq_u32" => "eq_u32",
        "lg_i32" => "lg_i32",
        "lg_u32" => "lg_u32",
        "gt_i32" => "lt_i32",
        "ge_i32" => "le_i32",
        "lt_i32" => "gt_i32",
        "le_i32" => "ge_i32",
        "gt_u32" => "lt_u32",
        "ge_u32" => "le_u32",
        "lt_u32" => "gt_u32",
        "le_u32" => "ge_u32",
        _ => return None,
    })
}

/// An operand of `inst` that the program fixes: an inline integer, a literal, or an SGPR a
/// constant move wrote.
fn constant(p: &Program, defs: &Defs, inst: &Inst, o: &Operand) -> Option<u32> {
    match *o {
        Operand::Const(c @ 128..=208) => crate::resource::inline(c),
        Operand::Literal(k) => Some(k),
        _ => value_constant(p, defs, scalar(inst, o)?),
    }
}

/// A value that an `s_mov_b32` of a constant or an `s_movk_i32` wrote.
fn value_constant(p: &Program, defs: &Defs, v: Value) -> Option<u32> {
    let inst = def_inst(p, defs, v)?;
    let Fields::Sop { src, imm, .. } = &inst.fields else {
        return None;
    };
    match inst.name() {
        "s_movk_i32" => Some(i32::from((*imm)? as i16) as u32),
        "s_mov_b32" => match *src.first()? {
            Operand::Const(c @ 128..=208) => crate::resource::inline(c),
            Operand::Literal(k) => Some(k),
            _ => None,
        },
        _ => None,
    }
}

/// `v` as a phi plus a constant, through adds and subtracts of constants (wrapping).
fn offset(p: &Program, defs: &Defs, v: Value) -> Option<(Value, u32)> {
    let mut v = v;
    let mut sum = 0u32;
    // (no chain is longer than the program)
    for _ in 0..=p.blocks.iter().map(|b| b.insts.len()).sum::<usize>() {
        let Some(inst) = def_inst(p, defs, v) else {
            return matches!(defs.get(&v), Some((_, None))).then_some((v, sum));
        };
        let Fields::Sop { dst, src, imm } = &inst.fields else {
            return None;
        };
        let name = inst.name();
        let (from, k) = match name {
            "s_addk_i32" => (
                scalar(inst, dst.as_ref()?)?,
                i32::from((*imm)? as i16) as u32,
            ),
            "s_add_i32" | "s_add_u32" | "s_sub_i32" | "s_sub_u32" => {
                let (a, b) = (src.first()?, src.get(1)?);
                let sub = name.starts_with("s_sub");
                match (constant(p, defs, inst, a), constant(p, defs, inst, b)) {
                    (None, Some(k)) => (scalar(inst, a)?, if sub { k.wrapping_neg() } else { k }),
                    (Some(k), None) if !sub => (scalar(inst, b)?, k),
                    _ => return None,
                }
            }
            _ => return None,
        };
        sum = sum.wrapping_add(k);
        v = from;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::{Parts, lower};
    use crate::emit::LOOP_TRIPS_IN_TEST;
    use crate::native::{HwStage, NativeProgram, StageIo};
    use crate::{io, ir, resource, structure};

    const S_ENDPGM: u32 = 0xBF81_0000;
    /// `s_mov_b32 s2, 0`
    const MOV_S2_0: u32 = 0xBE82_0380;
    /// `s_add_i32 s2, s2, 1`
    const ADD_S2_1: u32 = 0x8102_8102;
    /// `s_cbranch_scc0` and `s_cbranch_scc1`.
    const SCC0: u32 = 0xBF84;
    const SCC1: u32 = 0xBF85;

    /// `s_cmpk_eq_i32 s<n>, bound`
    fn cmpk_eq(n: u32, bound: u16) -> u32 {
        0xB180_0000 | (n << 16) | u32::from(bound)
    }

    /// A branch `op` at dword `at` back to dword `to`.
    fn back(op: u32, at: usize, to: usize) -> u32 {
        (op << 16) | u32::from((to as i32 - at as i32 - 1) as i16 as u16)
    }

    /// The iteration cap of each loop of a pixel program of `words`, with `HLE_LOOP_TRIPS` `on`
    /// or off.
    fn caps(words: &[u32], on: bool) -> Vec<u32> {
        let native = NativeProgram {
            stage: HwStage::Ps,
            wave64: false,
            vgprs: 8,
            layout: vec![],
            used: vec![],
            io: StageIo::Ps {
                inputs: vec![],
                input_addr: 0,
                db_shader_control: 0,
                patches: vec![],
            },
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        };
        let p = ir::build(&native.code, false, 8).unwrap();
        let st = structure::structure(&p).unwrap();
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
        let io = io::raise(&p, &native).unwrap();
        LOOP_TRIPS_IN_TEST.with(|t| t.set(Some(on)));
        let lowered = lower(&Parts {
            native: &native,
            p: &p,
            st: &st,
            io: &io,
            res: &res,
            inputs: vec![],
            outputs: vec![],
            prims: vec![],
            mesh_stride: 0,
        });
        LOOP_TRIPS_IN_TEST.with(|t| t.set(None));
        lowered.unwrap().loop_caps
    }

    /// `s2` from 0, `adds` times plus 1 a round, until it equals `bound`.
    fn counted_loop(adds: usize, bound: u16) -> Vec<u32> {
        let mut w = vec![MOV_S2_0];
        w.extend(std::iter::repeat_n(ADD_S2_1, adds));
        w.push(cmpk_eq(2, bound));
        w.push(back(SCC0, w.len(), 1));
        w.push(S_ENDPGM);
        w
    }

    #[test]
    fn a_loop_of_fixed_trip_count_runs_every_iteration() {
        for (adds, bound, trips) in [
            (4, 0x400, 256),
            (2, 0x400, 512),
            (1, 0x100, 256),
            (1, 0x7FFF, 0x7FFF),
        ] {
            assert_eq!(
                caps(&counted_loop(adds, bound), true),
                [trips],
                "{adds} adds to {bound:#x}"
            );
        }
        // Fewer iterations than the pixel cap: the cap.
        assert_eq!(caps(&counted_loop(1, 0x40), true), [128]);
        // A bound the counter steps over (2, 4, ... never 0x401): the cap.
        assert_eq!(caps(&counted_loop(2, 0x401), true), [128]);
    }

    #[test]
    fn with_the_switch_off_every_loop_keeps_its_cap() {
        assert_eq!(caps(&counted_loop(4, 0x400), false), [128]);
        assert_eq!(caps(&counted_loop(2, 0x400), false), [128]);
    }

    /// The three loop shapes of the title's environment-BRDF program `a467d848ace5810d`: a
    /// counter stepped four times a round, one stepped through another register (`s1` to `s0`
    /// and back), and one stepped twice.
    #[test]
    fn the_brdf_table_loops_run_in_full() {
        let w = [
            MOV_S2_0,
            ADD_S2_1, // 1: loop of s2
            ADD_S2_1,
            ADD_S2_1,
            ADD_S2_1,
            cmpk_eq(2, 0x400),
            back(SCC0, 6, 1),
            0xBE81_0380, // s_mov_b32 s1, 0
            0x8100_8101, // 8: s_add_i32 s0, s1, 1
            0x8100_8100, // s_add_i32 s0, s0, 1
            0x8100_8100, // s_add_i32 s0, s0, 1
            0x8101_8100, // s_add_i32 s1, s0, 1
            cmpk_eq(1, 0x400),
            back(SCC0, 13, 8),
            0xBE85_0380, // s_mov_b32 s5, 0
            0x8105_8105, // 15: s_add_i32 s5, s5, 1
            0x8105_8105, // s_add_i32 s5, s5, 1
            cmpk_eq(5, 0x400),
            back(SCC0, 18, 15),
            S_ENDPGM,
        ];
        assert_eq!(caps(&w, true), [256, 256, 512]);
        assert_eq!(caps(&w, false), [128, 128, 128]);
    }

    /// The body branches between the counter's steps, as the BRDF program's does.
    #[test]
    fn the_counter_may_step_in_several_blocks() {
        let w = [
            MOV_S2_0,
            ADD_S2_1,    // 1: loop
            0x7C02_0080, // v_cmp_lt_f32 vcc, 0, v0
            0xBF86_0001, // s_cbranch_vccz to 5
            0x7E02_0300, // v_mov_b32 v1, v0
            ADD_S2_1,    // 5
            cmpk_eq(2, 0x200),
            back(SCC0, 7, 1),
            S_ENDPGM,
        ];
        assert_eq!(caps(&w, true), [256]);
    }

    #[test]
    fn counting_down_and_swapped_compares_are_counted() {
        let down = [
            0xB002_0100, // s_movk_i32 s2, 0x100
            0x8182_8102, // 1: s_sub_i32 s2, s2, 1
            0xBF07_8002, // s_cmp_lg_u32 s2, 0
            back(SCC1, 3, 1),
            S_ENDPGM,
        ];
        assert_eq!(caps(&down, true), [256]);
        let swapped = [
            MOV_S2_0,
            ADD_S2_1,    // 1
            0xBF08_02FF, // s_cmp_gt_u32 200, s2: while s2 < 200
            200,
            back(SCC1, 4, 1),
            S_ENDPGM,
        ];
        assert_eq!(caps(&swapped, true), [200]);
    }

    /// `v_readfirstlane_b32 s3, v0`: data in an SGPR.
    const S3_FROM_V0: u32 = 0x7E06_0500;

    #[test]
    fn a_loop_bounded_or_started_by_data_keeps_its_cap() {
        let bound_by_data = [
            S3_FROM_V0,
            MOV_S2_0,
            ADD_S2_1,    // 2
            0xBF06_0302, // s_cmp_eq_u32 s2, s3
            back(SCC0, 4, 2),
            S_ENDPGM,
        ];
        assert_eq!(caps(&bound_by_data, true), [128]);
        let started_by_data = [
            S3_FROM_V0,
            0xBE82_0303, // s_mov_b32 s2, s3
            ADD_S2_1,    // 2
            cmpk_eq(2, 0x100),
            back(SCC0, 4, 2),
            S_ENDPGM,
        ];
        assert_eq!(caps(&started_by_data, true), [128]);
        // A counter set again in the body steps nowhere.
        let set_again = [
            MOV_S2_0,
            ADD_S2_1,    // 1
            0xBE82_0385, // s_mov_b32 s2, 5
            cmpk_eq(2, 0x100),
            back(SCC0, 4, 1),
            S_ENDPGM,
        ];
        assert_eq!(caps(&set_again, true), [128]);
    }

    #[test]
    fn a_loop_longer_than_the_ceiling_keeps_its_cap() {
        let with_bound = |k: u32| {
            [
                MOV_S2_0,
                ADD_S2_1,    // 1
                0xBF06_FF02, // s_cmp_eq_u32 s2, literal
                k,
                back(SCC0, 4, 1),
                S_ENDPGM,
            ]
        };
        assert_eq!(caps(&with_bound(0x1_0000), true), [1 << 16]);
        assert_eq!(caps(&with_bound(0x1_0001), true), [128]);
    }
}
