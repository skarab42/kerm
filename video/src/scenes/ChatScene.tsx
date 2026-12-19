import React from 'react';
import { AbsoluteFill, OffthreadVideo, staticFile, useCurrentFrame } from 'remotion';
import { MODULES, RADIUS, UI_COLORS } from '../brand';
import { HardwareIndexRail } from '../components/HardwareIndexRail';
import {
  CHAT_DURATION,
  STAGE_HEIGHT,
  STAGE_LEFT,
  STAGE_TOP,
  STAGE_WIDTH,
  computeStageEnvelope,
} from '../timeline';

// Synchronized to the beats in `docs/demos/chat/showcase-chat.tape` (60fps local frames),
// ending cleanly at `> /meet` right before `MeetScene` continues into full-screen `kerm-meet`.
const FEATURE_BEATS = [
  { num: '01', label: 'Markdown', start: 0, end: 188 },
  { num: '02', label: 'Ctrl+K & Reactions', start: 188, end: 452 },
  { num: '03', label: 'Threads & Pusher', start: 452, end: 722 },
  { num: '04', label: '/search', start: 722, end: 910 },
  { num: '05', label: '/theme & /meet', start: 910, end: CHAT_DURATION },
] as const;

export const ChatScene: React.FC = () => {
  const frame = useCurrentFrame();
  const accent = MODULES.chat.accent;

  // Crisp hardware unfold right as InstrumentHeader finishes docking, then 100% stillness
  const { stageOpacity, stageScale, totalClipPct, railOpacity } = computeStageEnvelope(
    frame,
    CHAT_DURATION,
  );

  return (
    <AbsoluteFill style={{ overflow: 'hidden' }}>
      {/* Real 1480x760 VHS capture aligned directly underneath the persistent InstrumentHeader */}
      <div
        style={{
          position: 'absolute',
          left: STAGE_LEFT,
          top: STAGE_TOP,
          width: STAGE_WIDTH,
          height: STAGE_HEIGHT,
          borderRadius: RADIUS.window,
          overflow: 'hidden',
          border: `1px solid ${UI_COLORS.borderSubtle}`,
          boxShadow: '0 28px 72px rgba(0,0,0,0.65)',
          backgroundColor: '#11111B',
          opacity: stageOpacity,
          transform: stageScale === 1 ? 'none' : `scale(${stageScale})`,
          clipPath:
            totalClipPct === 0 ? 'none' : `inset(${totalClipPct}% 0 0 0 round ${RADIUS.window}px)`,
        }}
      >
        <OffthreadVideo
          src={staticFile('captures/chat-showcase.mp4')}
          trimAfter={CHAT_DURATION}
          muted
          style={{
            width: STAGE_WIDTH,
            height: STAGE_HEIGHT,
            display: 'block',
          }}
        />
      </div>

      {/* Minimal hardware index rail aligned to 1480px (zero rounded pill clutter) */}
      <HardwareIndexRail
        beats={FEATURE_BEATS}
        accent={accent}
        accentRgb="56, 189, 248"
        opacity={railOpacity}
      />
    </AbsoluteFill>
  );
};
