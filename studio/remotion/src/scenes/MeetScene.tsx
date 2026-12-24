import React from 'react';
import {
  AbsoluteFill,
  OffthreadVideo,
  Sequence,
  interpolate,
  staticFile,
  useCurrentFrame,
} from 'remotion';
import { MODULES, RADIUS, UI_COLORS } from '../brand';
import { HardwareIndexRail } from '../components/HardwareIndexRail';
import {
  EASE_SPLIT,
  MEET_DURATION,
  STAGE_HEIGHT,
  STAGE_LEFT,
  STAGE_TOP,
  STAGE_WIDTH,
  computeStageEnvelope,
} from '../timeline';

// Phase 1: full-screen `kerm-meet` (`@alice`, `laurent`) captured directly from `chat-showcase.mp4`
// strictly after `kerm-meet` is fully rendered (33.20s..37.80s @ 60fps = 276 frames, strictly before Ctrl+C at 38.2s).
const MEET_HANDOFF_FRAME = 1992;
const MEET_HANDOFF_END = 2268;

// Smooth 54-frame (0.90s) split-screen transition with a 12-frame right-pane stagger:
// left pane + full-screen crossfade over 180..222 (42f), right pane unfolds over 192..234 (42f).
const SPLIT_START = 180;
const SPLIT_LEFT_DURATION = 42;
const SPLIT_RIGHT_STAGGER = 12;
const SPLIT_LEFT_END = SPLIT_START + SPLIT_LEFT_DURATION; // 222
const SPLIT_RIGHT_START = SPLIT_START + SPLIT_RIGHT_STAGGER; // 192
const SPLIT_END = SPLIT_RIGHT_START + SPLIT_LEFT_DURATION; // 234 (54 frames total)

// Phase 2: simultaneous 50/50 split-screen (`732 + 16 + 732 = 1480` pixel-exact with border-box).
const SPLIT_PANE_WIDTH = 732;
const SPLIT_GAP = 16;
const SPLIT_DURATION = MEET_DURATION - SPLIT_START; // 1056 frames (17.60s; strictly < 17.8s in both Alex & Alice)

const MEET_BEATS = [
  { num: '01', label: '/meet @alice', start: 0, end: SPLIT_START },
  { num: '02', label: 'alice@workstation', start: SPLIT_START, end: 528 },
  { num: '03', label: 'Live Camera & Hand', start: 528, end: 876 },
  { num: '04', label: 'Bidirectional XMPP', start: 876, end: MEET_DURATION },
] as const;

const PANE_FRAME_STYLE: React.CSSProperties = {
  boxSizing: 'border-box',
  borderRadius: RADIUS.window,
  overflow: 'hidden',
  border: `1px solid ${UI_COLORS.borderSubtle}`,
  boxShadow: '0 28px 72px rgba(0,0,0,0.65)',
  backgroundColor: '#11111B',
};

export const MeetScene: React.FC = () => {
  const frame = useCurrentFrame();
  const accent = MODULES.meet.accent;

  const { stageOpacity, stageScale, totalClipPct, railOpacity } = computeStageEnvelope(
    frame,
    MEET_DURATION,
  );

  // Smooth 54-frame hardware split: left pane transitions over 42f, right pane unfolds with a 12f stagger
  const leftProgress = interpolate(frame, [SPLIT_START, SPLIT_LEFT_END], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_SPLIT,
  });
  const rightProgress = interpolate(frame, [SPLIT_RIGHT_START, SPLIT_END], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_SPLIT,
  });

  const fullScreenOpacity = 1 - leftProgress;
  const fullScreenScale = interpolate(leftProgress, [0, 1], [1, 0.985]);

  const leftScale = interpolate(leftProgress, [0, 1], [0.985, 1]);
  const leftClipPct = interpolate(leftProgress, [0, 1], [6, 0]);

  const rightScale = interpolate(rightProgress, [0, 1], [0.985, 1]);
  const rightTranslateX = interpolate(rightProgress, [0, 1], [14, 0]);
  const rightClipPct = interpolate(rightProgress, [0, 1], [6, 0]);

  return (
    <AbsoluteFill style={{ overflow: 'hidden' }}>
      <div
        style={{
          position: 'absolute',
          left: STAGE_LEFT,
          top: STAGE_TOP,
          width: STAGE_WIDTH,
          height: STAGE_HEIGHT,
          opacity: stageOpacity,
          transform: stageScale === 1 ? 'none' : `scale(${stageScale})`,
          clipPath:
            totalClipPct === 0 ? 'none' : `inset(${totalClipPct}% 0 0 0 round ${RADIUS.window}px)`,
        }}
      >
        {/* Phase 1: Real full-screen `kerm-meet` right after `/meet @alice` handoff from `kerm-chat` */}
        <Sequence from={0} durationInFrames={SPLIT_LEFT_END}>
          <div
            style={{
              ...PANE_FRAME_STYLE,
              position: 'absolute',
              inset: 0,
              opacity: fullScreenOpacity,
              transform: fullScreenScale === 1 ? 'none' : `scale(${fullScreenScale})`,
            }}
          >
            <OffthreadVideo
              src={staticFile('captures/chat-showcase.mp4')}
              trimBefore={MEET_HANDOFF_FRAME}
              trimAfter={MEET_HANDOFF_END}
              muted
              style={{
                width: '100%',
                height: '100%',
                display: 'block',
              }}
            />
          </div>
        </Sequence>

        {/* Phase 2: Simultaneous 50/50 split-screen (Alex in `@alice` on left, Alice from shell -> Lobby -> `acme-alice` on right) */}
        <Sequence from={SPLIT_START} durationInFrames={SPLIT_DURATION}>
          <div
            style={{
              position: 'absolute',
              inset: 0,
              display: 'flex',
              gap: SPLIT_GAP,
            }}
          >
            <div
              style={{
                ...PANE_FRAME_STYLE,
                width: SPLIT_PANE_WIDTH,
                height: STAGE_HEIGHT,
                opacity: leftProgress,
                transform: leftScale === 1 ? 'none' : `scale(${leftScale})`,
                clipPath:
                  leftClipPct === 0
                    ? 'none'
                    : `inset(${leftClipPct}% 0 0 0 round ${RADIUS.window}px)`,
              }}
            >
              <OffthreadVideo
                src={staticFile('captures/meet-split-alex.mp4')}
                trimAfter={SPLIT_DURATION}
                muted
                style={{
                  width: '100%',
                  height: '100%',
                  display: 'block',
                }}
              />
            </div>

            <div
              style={{
                ...PANE_FRAME_STYLE,
                width: SPLIT_PANE_WIDTH,
                height: STAGE_HEIGHT,
                opacity: rightProgress,
                transform:
                  rightScale === 1 && rightTranslateX === 0
                    ? 'none'
                    : `translateX(${rightTranslateX}px) scale(${rightScale})`,
                clipPath:
                  rightClipPct === 0
                    ? 'none'
                    : `inset(${rightClipPct}% 0 0 0 round ${RADIUS.window}px)`,
              }}
            >
              <OffthreadVideo
                src={staticFile('captures/meet-split-alice.mp4')}
                trimAfter={SPLIT_DURATION}
                muted
                style={{
                  width: '100%',
                  height: '100%',
                  display: 'block',
                }}
              />
            </div>
          </div>
        </Sequence>
      </div>

      {/* Matching minimal hardware index rail aligned to 1480px */}
      <HardwareIndexRail
        beats={MEET_BEATS}
        accent={accent}
        accentRgb="52, 211, 153"
        opacity={railOpacity}
      />
    </AbsoluteFill>
  );
};
