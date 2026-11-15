// SPDX-License-Identifier: MIT OR Apache-2.0
//! Dirty-area joining (LVGL patch 0010): two areas are redrawn as one while
//! their union costs less than both plus `LV_REFR_AREA_OVERHEAD_PX`.

use core::sync::atomic::{AtomicU32, Ordering};

use oxivgl_sys::*;

use crate::common::ensure_init;

const W: i32 = 320;
const H: i32 = 240;
const STRIPE_W: i32 = 100;
const STRIPE_H: i32 = 10;

static FLUSHES: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn count_flush(disp: *mut lv_display_t, _area: *const lv_area_t, _px: *mut u8) {
    FLUSHES.fetch_add(1, Ordering::Relaxed);
    // SAFETY: `disp` is the display LVGL is flushing.
    unsafe { lv_display_flush_ready(disp) };
}

/// How many flushes one refresh takes after invalidating two stripes at `y_a`
/// and `y_b`, on a PARTIAL display whose buffer holds the whole screen, so
/// every dirty area is exactly one flush.
fn flushes_for_stripes(y_a: i32, y_b: i32) -> u32 {
    ensure_init();
    let buf = vec![0u8; (W * H * 2) as usize].leak();
    // SAFETY: LVGL is initialised and used from this thread only; `buf` lives
    // for the process, and the display is deleted before the default returns.
    unsafe {
        let prev = lv_display_get_default();
        let disp = lv_display_create(W, H);
        assert!(!disp.is_null());
        lv_display_set_color_format(disp, lv_color_format_t_LV_COLOR_FORMAT_RGB565);
        lv_display_set_buffers(
            disp,
            buf.as_mut_ptr().cast(),
            core::ptr::null_mut(),
            buf.len() as u32,
            lv_display_render_mode_t_LV_DISPLAY_RENDER_MODE_PARTIAL,
        );
        lv_display_set_flush_cb(disp, Some(count_flush));
        lv_display_set_default(disp);
        let screen = lv_display_get_screen_active(disp);
        let stripe = |y| {
            let obj = lv_obj_create(screen);
            lv_obj_remove_style_all(obj);
            lv_obj_set_pos(obj, 0, y);
            lv_obj_set_size(obj, STRIPE_W, STRIPE_H);
            obj
        };
        let (a, b) = (stripe(y_a), stripe(y_b));
        lv_refr_now(disp);
        FLUSHES.store(0, Ordering::Relaxed);
        lv_obj_invalidate(a);
        lv_obj_invalidate(b);
        lv_refr_now(disp);
        let flushes = FLUSHES.load(Ordering::Relaxed);
        lv_display_set_default(prev);
        lv_display_delete(disp);
        flushes
    }
}

/// Areas that touch have a union exactly as large as both: any overhead joins them.
#[test]
fn touching_stripes_join_at_any_overhead() {
    let expected = if LV_REFR_AREA_OVERHEAD_PX > 0 { 1 } else { 2 };
    assert_eq!(flushes_for_stripes(0, STRIPE_H), expected);
}

/// Far apart, the union redraws more pixels between them than one area's overhead.
#[test]
fn distant_stripes_stay_apart() {
    let y_b = H - STRIPE_H;
    let union = (STRIPE_W * H) as u32;
    let both = (2 * STRIPE_W * STRIPE_H) as u32;
    assert!(
        union >= both + LV_REFR_AREA_OVERHEAD_PX,
        "the stripes must be farther apart than the overhead"
    );
    assert_eq!(flushes_for_stripes(0, y_b), 2);
}
