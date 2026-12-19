import React from 'react';
import {
  AbsoluteFill,
  Easing,
  OffthreadVideo,
  interpolate,
  staticFile,
  useCurrentFrame,
} from 'remotion';
import { FONT_MONO, FONT_SANS, MODULES, UI_COLORS } from '../brand';
import { DotMatrix } from '../components/DotMatrix';

const EASE_OUT = Easing.bezier(0.22, 1, 0.36, 1);

const VIDEO_WIDTH = 1480;
const VIDEO_HEIGHT = 760;

// Synchronized to the 4 beats in `docs/demos/chat/showcase-chat.tape` (60fps local frames).
const FEATURE_BEATS = [
  { label: 'Rich Markdown & Reactions', start: 0, end: 132 },
  { label: 'Quick Switcher (Ctrl+K)', start: 132, end: 324 },
  { label: 'Dedicated Threads & Pusher v7', start: 324, end: 618 },
  { label: 'Live /theme Preview', start: 618, end: 924 },
] as const;

export const ChatScene: React.FC = () => {
  const frame = useCurrentFrame();
  const accent = MODULES.chat.accent;

  // Total: 924 frames = 15.4s @ 60fps (24-frame crossfade envelope with Intro & Meet).
  const sceneEnter = interpolate(frame, [0, 28], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const sceneExit = interpolate(frame, [890, 922], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const sceneOpacity = sceneEnter * (1 - sceneExit);
  const stageY =
    interpolate(sceneEnter, [0, 1], [16, 0]) + interpolate(sceneExit, [0, 1], [0, -18]);
  const stageScale = interpolate(sceneEnter, [0, 1], [0.985, 1]);

  return (
    <AbsoluteFill
      style={{
        justifyContent: 'center',
        alignItems: 'center',
        opacity: sceneOpacity,
        overflow: 'hidden',
      }}
    >
      {/* Subtle module ambient glow */}
      <div
        style={{
          position: 'absolute',
          width: 980,
          height: 640,
          borderRadius: 999,
          background: `radial-gradient(circle, ${accent}1E 0%, transparent 68%)`,
          filter: 'blur(36px)',
          pointerEvents: 'none',
        }}
      />

      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: 22,
          zIndex: 2,
          transform: `translateY(${stageY}px) scale(${stageScale})`,
        }}
      >
        {/* Minimal brand header aligned to the 1480px capture width */}
        <div
          style={{
            width: VIDEO_WIDTH,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '0 4px',
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 18 }}>
            <DotMatrix moduleId="chat" size={44} staggerStartFrame={4} />
            <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
              <span
                style={{
                  fontFamily: FONT_SANS,
                  fontSize: 34,
                  fontWeight: 700,
                  color: UI_COLORS.primary,
                  letterSpacing: '-0.04em',
                  lineHeight: 1,
                }}
              >
                kerm
              </span>
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 18,
                  fontWeight: 600,
                  color: accent,
                  backgroundColor: `${accent}20`,
                  border: `1px solid ${accent}38`,
                  padding: '5px 11px',
                  borderRadius: 8,
                  lineHeight: 1,
                }}
              >
                /chat
              </span>
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 16 }}>
            <span style={{ fontFamily: FONT_SANS, fontSize: 17, color: UI_COLORS.secondary }}>
              {MODULES.chat.tagline}
            </span>
            <span
              style={{
                fontFamily: FONT_MONO,
                fontSize: 12,
                color: UI_COLORS.muted,
                letterSpacing: '0.1em',
                padding: '4px 10px',
                borderRadius: 6,
                backgroundColor: 'rgba(255,255,255,0.03)',
                border: `1px solid ${UI_COLORS.borderSubtle}`,
              }}
            >
              {MODULES.chat.code}
            </span>
          </div>
        </div>

        {/* Real 1480x760 VHS capture (includes macOS WindowBar Colorful chrome) */}
        <div
          style={{
            width: VIDEO_WIDTH,
            height: VIDEO_HEIGHT,
            borderRadius: 14,
            overflow: 'hidden',
            border: `1px solid ${UI_COLORS.borderSubtle}`,
            boxShadow: `0 36px 90px rgba(0,0,0,0.68), 0 0 110px ${accent}24`,
            backgroundColor: '#1E1E2E',
          }}
        >
          <OffthreadVideo
            src={staticFile('captures/chat-showcase.mp4')}
            trimAfter={924}
            muted
            style={{
              width: VIDEO_WIDTH,
              height: VIDEO_HEIGHT,
              display: 'block',
            }}
          />
        </div>

        {/* Synchronized feature callout pills */}
        <div style={{ display: 'flex', gap: 14, fontFamily: FONT_MONO, fontSize: 14 }}>
          {FEATURE_BEATS.map((beat, idx) => {
            const isActive = frame >= beat.start && frame < beat.end;
            const pillIn = interpolate(frame, [10 + idx * 5, 32 + idx * 5], [0, 1], {
              extrapolateLeft: 'clamp',
              extrapolateRight: 'clamp',
              easing: EASE_OUT,
            });
            return (
              <span
                key={beat.label}
                style={{
                  padding: '7px 15px',
                  borderRadius: 99,
                  backgroundColor: isActive ? `${accent}1C` : 'rgba(255,255,255,0.04)',
                  border: `1px solid ${isActive ? `${accent}88` : UI_COLORS.borderSubtle}`,
                  color: isActive ? UI_COLORS.primary : UI_COLORS.muted,
                  boxShadow: isActive ? `0 0 20px ${accent}22` : 'none',
                  opacity: pillIn,
                  transform:
                    pillIn === 1
                      ? 'none'
                      : `translateY(${Math.round(interpolate(pillIn, [0, 1], [10, 0]))}px)`,
                }}
              >
                <span style={{ color: isActive ? accent : UI_COLORS.muted }}>●</span> {beat.label}
              </span>
            );
          })}
        </div>
      </div>
    </AbsoluteFill>
  );
};
