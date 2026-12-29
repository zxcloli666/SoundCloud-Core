use std::sync::Arc;

use super::Convolver;
use crate::fx::impulse::{HEAD_BLOCK, TAIL_BLOCK, from_time_domain};

#[test]
fn three_stage_convolver_matches_direct_convolution() {
    let ir_len = 17_000;
    let mut h_l = vec![0.0f32; ir_len];
    let mut h_r = vec![0.0f32; ir_len];
    h_l[0] = 0.5;
    h_l[511] = -0.3;
    h_l[2047] = 0.25;
    h_l[2048] = -0.35;
    h_l[8191] = 0.4;
    h_l[8192] = -0.25;
    h_l[16_500] = 0.2;
    h_r[17] = 0.6;
    h_r[2048] = 0.3;
    h_r[8192] = 0.35;
    h_r[15_999] = -0.15;

    let ir = Arc::new(from_time_domain(0, &h_l, &h_r, TAIL_BLOCK + 1));
    let mut conv = Convolver::new(ir);
    let total = 18_000;
    let mut out_l = Vec::with_capacity(total);
    let mut out_r = Vec::with_capacity(total);
    for i in 0..total {
        let (x_l, x_r) = if i == 0 {
            (1.0, 0.5)
        } else if i == 123 {
            (-0.4, 0.8)
        } else {
            (0.0, 0.0)
        };
        let (yl, yr) = conv.process(x_l, x_r);
        out_l.push(yl);
        out_r.push(yr);
    }

    let mut max_err = 0.0f32;
    for t in HEAD_BLOCK..total {
        let n = t - HEAD_BLOCK;
        let exp_l = h_l.get(n).copied().unwrap_or(0.0) * 1.0
            + if n >= 123 {
                h_l.get(n - 123).copied().unwrap_or(0.0) * -0.4
            } else {
                0.0
            };
        let exp_r = h_r.get(n).copied().unwrap_or(0.0) * 0.5
            + if n >= 123 {
                h_r.get(n - 123).copied().unwrap_or(0.0) * 0.8
            } else {
                0.0
            };
        max_err = max_err
            .max((out_l[t] - exp_l).abs())
            .max((out_r[t] - exp_r).abs());
    }
    assert!(max_err < 1e-5, "{max_err}");
}
