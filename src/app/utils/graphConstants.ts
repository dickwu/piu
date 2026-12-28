// src/app/utils/graphConstants.ts
// Consolidated visual constants for graph rendering (GitNexus pattern)

// --- Animation Config ---
export const ANIMATION_CONFIG = {
  focus: { duration: 160, oscillation: 0 },
  pulse: { duration: 2000, oscillation: 0.8 },
  ripple: { duration: 3000, oscillation: 1.2 },
  glow: { duration: 4000, oscillation: 0.6 },
} as const

export type AnimationTypeName = keyof typeof ANIMATION_CONFIG

// --- Sigma Camera ---
export const CAMERA = {
  minRatio: 0.002,
  maxRatio: 50,
  zoomDuration: 200,
  focusDuration: 400,
  resetDuration: 300,
  focusRatio: 0.15,
} as const

export const NOVERLAP_MAX_ITERATIONS = 200
export const NOVERLAP_MARGIN = 14
