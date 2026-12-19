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
  EASE_OUT,
  MEET_DURATION,
  STAGE_HEIGHT,
  STAGE_LEFT,
  STAGE_TOP,
  STAGE_WIDTH,
  computeStageEnvelope,
} from '../timeline';

// Phase 1: full-screen `kerm-meet` captured directly from `chat-showcase.mp4` after `/meet` (21.0s..24.8s @ 60fps).
const MEET_HANDOFF_FRAME = 1260;
const MEET_HANDOFF_END = 1488;
const SPLIT_START = 180;
const SPLIT_TRANSITION = 30;
const SPLIT_END = SPLIT_START + SPLIT_TRANSITION;

// Phase 2: simultaneous 50/50 split-screen (`732 + 16 + 732 = 1480`).
const SPLIT_PANE_WIDTH = 732;
const SPLIT_GAP = 16;
const SPLIT_DURATION = MEET_DURATION - SPLIT_START; // 720 frames (12.0s; strictly < 12.56s Ctrl+C in both MP4s)

const MEET_BEATS = [
  { num: '01', label: '/meet from Chat', start: 0, end: SPLIT_START },
  { num: '02', label: 'Standalone Lobby', start: SPLIT_START, end: 330 },
  { num: '03', label: 'Live XMPP & VU', start: 330, end: 600 },
  { num: '04', label: 'Halfblocks Video', start: 600, end: MEET_DURATION },
] as const;

const PANE_FRAME_STYLE: React.CSSProperties = {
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

  // Smooth hardware handoff from full-screen `kerm-meet` into the 50/50 Alex & Alice split
  const splitProgress = interpolate(frame, [SPLIT_START, SPLIT_END], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const fullScreenOpacity = 1 - splitProgress;
  const fullScreenScale = interpolate(splitProgress, [0, 1], [1, 0.985]);
  const splitClipPct = interpolate(splitProgress, [0, 1], [8, 0]);
  const splitPaneScale = interpolate(splitProgress, [0, 1], [0.985, 1]);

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
        {/* Phase 1: Real full-screen `kerm-meet` right after `/meet` handoff from `kerm-chat` */}
        <Sequence from={0} durationInFrames={SPLIT_END}>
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
                width: STAGE_WIDTH,
                height: STAGE_HEIGHT,
                display: 'block',
              }}
            />
          </div>
        </Sequence>

        {/* Phase 2: Simultaneous 50/50 split-screen (Alex in #dev on left, Alice from Lobby -> #dev on right) */}
        <Sequence from={SPLIT_START} durationInFrames={SPLIT_DURATION}>
          <div
            style={{
              position: 'absolute',
              inset: 0,
              display: 'flex',
              gap: SPLIT_GAP,
              opacity: splitProgress,
              transform: splitPaneScale === 1 ? 'none' : `scale(${splitPaneScale})`,
              clipPath:
                splitClipPct === 0
                  ? 'none'
                  : `inset(${splitClipPct}% 0 0 0 round ${RADIUS.window}px)`,
            }}
          >
            <div style={{ ...PANE_FRAME_STYLE, width: SPLIT_PANE_WIDTH, height: STAGE_HEIGHT }}>
              <OffthreadVideo
                src={staticFile('captures/meet-split-alex.mp4')}
                trimAfter={SPLIT_DURATION}
                muted
                style={{
                  width: SPLIT_PANE_WIDTH,
                  height: STAGE_HEIGHT,
                  display: 'block',
                }}
              />
            </div>

            <div style={{ ...PANE_FRAME_STYLE, width: SPLIT_PANE_WIDTH, height: STAGE_HEIGHT }}>
              <OffthreadVideo
                src={staticFile('captures/meet-split-alice.mp4')}
                trimAfter={SPLIT_DURATION}
                muted
                style={{
                  width: SPLIT_PANE_WIDTH,
                  height: STAGE_HEIGHT,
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
