import React from 'react';
import { AbsoluteFill, OffthreadVideo, interpolate, staticFile, useCurrentFrame } from 'remotion';
import { FONT_MONO, MODULES, RADIUS, UI_COLORS } from '../brand';
import { HardwareIndexRail } from '../components/HardwareIndexRail';
import {
  CHAT_DURATION,
  EASE_OUT,
  STAGE_HEIGHT,
  STAGE_LEFT,
  STAGE_TOP,
  STAGE_WIDTH,
  computeStageEnvelope,
} from '../timeline';

// Synchronized to the verified beat timestamps in `docs/demos/chat/showcase-chat.tape` (60fps local frames),
// holding `> /meet @alice` cleanly before `Enter` (32.60s < 32.80s) so `MeetScene` continues with zero shell flash.
const FEATURE_BEATS = [
  { num: '01', label: 'Markdown', start: 0, end: 192 },
  { num: '02', label: 'Ctrl+K & Reactions', start: 192, end: 714 },
  { num: '03', label: 'Threads & Pusher', start: 714, end: 1164 },
  { num: '04', label: '/search', start: 1164, end: 1428 },
  { num: '05', label: '/theme & /meet @alice', start: 1428, end: CHAT_DURATION },
] as const;

// Hardware command callout timed to `/meet @al` -> `/meet @alice` (30.50s..32.60s in `chat-showcase.mp4`).
const MEET_HUD_START = 1830;

export const ChatScene: React.FC = () => {
  const frame = useCurrentFrame();
  const accent = MODULES.chat.accent;

  // Crisp hardware unfold right as InstrumentHeader finishes docking, then 100% stillness
  const { stageOpacity, stageScale, totalClipPct, railOpacity } = computeStageEnvelope(
    frame,
    CHAT_DURATION,
  );

  const hudProgress = interpolate(frame, [MEET_HUD_START, MEET_HUD_START + 14], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const hudOpacity = hudProgress * stageOpacity;
  const hudTranslateY = interpolate(hudProgress, [0, 1], [6, 0]);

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

        {/* Crisp hardware command callout HUD paired with `> /meet @alice` above the bottom bar */}
        {hudOpacity > 0.005 ? (
          <div
            style={{
              position: 'absolute',
              right: 24,
              bottom: 70,
              display: 'flex',
              alignItems: 'center',
              gap: 10,
              padding: '8px 14px',
              borderRadius: RADIUS.badge,
              backgroundColor: '#0F111A',
              border: `1px solid ${accent}`,
              boxShadow: '0 8px 24px rgba(0,0,0,0.55)',
              fontFamily: FONT_MONO,
              fontSize: 15,
              lineHeight: 1,
              letterSpacing: '0.01em',
              opacity: hudOpacity,
              transform: hudTranslateY === 0 ? 'none' : `translateY(${hudTranslateY}px)`,
              pointerEvents: 'none',
            }}
          >
            <span style={{ color: accent, fontWeight: 700 }}>▸</span>
            <span style={{ color: UI_COLORS.primary, fontWeight: 600 }}>/meet @alice</span>
            <span style={{ color: UI_COLORS.muted, padding: '0 2px' }}>→</span>
            <span style={{ color: MODULES.meet.accent, fontWeight: 500 }}>launching kerm-meet</span>
          </div>
        ) : null}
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
