#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

int32_t sc_dsp_process_interleaved_f32(
    uint64_t handle,
    float *ptr,
    uint32_t frames,
    uint16_t channels
);

uint8_t sc_dsp_is_bypassed(uint64_t handle);

#ifdef __cplusplus
}
#endif
