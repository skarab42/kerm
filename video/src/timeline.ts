import { Easing, interpolate } from 'remotion';

export const EASE_OUT = Easing.bezier(0.22, 1, 0.36, 1);
export const EASE_SPLIT = Easing.bezier(0.16, 1, 0.3, 1);

export const CANVAS_WIDTH = 1920;
export const CANVAS_HEIGHT = 1080;

export const STAGE_WIDTH = 1480;
export const STAGE_HEIGHT = 760;
export const STAGE_LEFT = (CANVAS_WIDTH - STAGE_WIDTH) / 2; // 220

export const DOCK_HEIGHT = 44;
export const RAIL_HEIGHT = 44;
export const STAGE_GAP = 20;

export const DOCK_TOP = 96;
export const STAGE_TOP = DOCK_TOP + DOCK_HEIGHT + STAGE_GAP; // 160
export const RAIL_TOP = STAGE_TOP + STAGE_HEIGHT + STAGE_GAP; // 940 (96px bottom margin)

export const HERO_TOP = 344;
export const HERO_HAIRLINE_WIDTH = 520;

export const INTRO_DURATION = 168;
export const CHAT_DURATION = 1338;
export const MEET_DURATION = 1080;
export const OUTRO_DURATION = 432;
export const CROSSFADE = 24;

export const DOCK_START = 120;
export const DOCK_END = 162;

export const CHAT_FROM = 138;
export const MEET_FROM = CHAT_FROM + CHAT_DURATION - CROSSFADE; // 1452
export const OUTRO_FROM = MEET_FROM + MEET_DURATION - CROSSFADE; // 2508
export const SHOWCASE_DURATION = OUTRO_FROM + OUTRO_DURATION; // 2940

export const MORPH_DURATION = 30;

export const OUTRO_UNDOCK_LOCAL_START = 200;
export const OUTRO_UNDOCK_LOCAL_END = 242;
export const UNDOCK_START = OUTRO_FROM + OUTRO_UNDOCK_LOCAL_START; // 2708
export const UNDOCK_END = OUTRO_FROM + OUTRO_UNDOCK_LOCAL_END; // 2750

export interface StageEnvelope {
  stageOpacity: number;
  stageScale: number;
  totalClipPct: number;
  railOpacity: number;
}

export function computeStageEnvelope(frame: number, duration: number): StageEnvelope {
  const unfold = interpolate(frame, [0, 24], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const foldOut = interpolate(frame, [duration - 28, duration - 2], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const stageOpacity = unfold * (1 - foldOut);
  const stageScale =
    interpolate(unfold, [0, 1], [0.985, 1]) * interpolate(foldOut, [0, 1], [1, 0.99]);
  const totalClipPct =
    interpolate(unfold, [0, 1], [6, 0]) + interpolate(foldOut, [0, 1], [0, 6]);
  const railOpacity =
    interpolate(frame, [8, 26], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE_OUT,
    }) *
    (1 - foldOut);

  return { stageOpacity, stageScale, totalClipPct, railOpacity };
}
