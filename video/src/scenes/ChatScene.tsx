import React from 'react';
import {
  AbsoluteFill,
  Easing,
  OffthreadVideo,
  interpolate,
  interpolateColors,
  staticFile,
  useCurrentFrame,
} from 'remotion';
import { FONT_MONO, FONT_SANS, MODULES, UI_COLORS } from '../brand';
import { DotMatrix } from '../components/DotMatrix';

const EASE_OUT = Easing.bezier(0.22, 1, 0.36, 1);

const VIDEO_WIDTH = 1480;
const VIDEO_HEIGHT = 760;

// Total: 1200 frames = 20.0s @ 60fps (24-frame crossfade envelope with Intro & Meet).
export const CHAT_DURATION = 1200;

// Synchronized to the 5 beats in `docs/demos/chat/showcase-chat.tape` (60fps local frames).
const FEATURE_BEATS = [
  { label: 'Markdown & Tables', start: 0, end: 188 },
  { label: 'Ctrl+K & Live Reactions', start: 188, end: 452 },
  { label: 'Threads & Pusher v7', start: 452, end: 722 },
  { label: 'Instant /search', start: 722, end: 910 },
  { label: 'Live /theme Preview', start: 910, end: CHAT_DURATION },
] as const;

export const ChatScene: React.FC = () => {
  const frame = useCurrentFrame();
  const accent = MODULES.chat.accent;

  const sceneEnter = interpolate(frame, [0, 28], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const sceneExit = interpolate(frame, [CHAT_DURATION - 34, CHAT_DURATION - 2], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const sceneOpacity = sceneEnter * (1 - sceneExit);
  const stageY =
    interpolate(sceneEnter, [0, 1], [16, 0]) + interpolate(sceneExit, [0, 1], [0, -18]);
  const stageScale =
    interpolate(sceneEnter, [0, 1], [0.985, 1]) * interpolate(sceneExit, [0, 1], [1, 0.99]);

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
            backgroundColor: '#11111B',
          }}
        >
          <OffthreadVideo
            src={staticFile('captures/chat-showcase.mp4')}
            trimAfter={CHAT_DURATION}
            muted
            style={{
              width: VIDEO_WIDTH,
              height: VIDEO_HEIGHT,
              display: 'block',
            }}
          />
        </div>

        {/* Synchronized feature callout pills */}
        <div style={{ display: 'flex', gap: 12, fontFamily: FONT_MONO, fontSize: 14 }}>
          {FEATURE_BEATS.map((beat, idx) => {
            const enterStrength =
              idx === 0
                ? 1
                : interpolate(frame, [beat.start - 6, beat.start + 6], [0, 1], {
                    extrapolateLeft: 'clamp',
                    extrapolateRight: 'clamp',
                    easing: EASE_OUT,
                  });
            const exitStrength =
              idx === FEATURE_BEATS.length - 1
                ? 1
                : interpolate(frame, [beat.end - 6, beat.end + 6], [1, 0], {
                    extrapolateLeft: 'clamp',
                    extrapolateRight: 'clamp',
                    easing: EASE_OUT,
                  });
            const activeStrength = Math.min(enterStrength, exitStrength);
            const beatProgress = interpolate(frame, [beat.start, beat.end], [0, 100], {
              extrapolateLeft: 'clamp',
              extrapolateRight: 'clamp',
            });
            const pillIn = interpolate(frame, [10 + idx * 5, 32 + idx * 5], [0, 1], {
              extrapolateLeft: 'clamp',
              extrapolateRight: 'clamp',
              easing: EASE_OUT,
            });
            const bgColor = interpolateColors(
              activeStrength,
              [0, 1],
              ['rgba(255,255,255,0.04)', `${accent}22`],
            );
            const borderColor = interpolateColors(
              activeStrength,
              [0, 1],
              [UI_COLORS.borderSubtle, `${accent}88`],
            );
            const textColor = interpolateColors(
              activeStrength,
              [0, 1],
              [UI_COLORS.muted, UI_COLORS.primary],
            );
            const dotColor = interpolateColors(activeStrength, [0, 1], [UI_COLORS.muted, accent]);
            const glowAlpha = Math.round(activeStrength * 40)
              .toString(16)
              .padStart(2, '0');
            return (
              <span
                key={beat.label}
                style={{
                  position: 'relative',
                  overflow: 'hidden',
                  padding: '7px 14px',
                  borderRadius: 99,
                  backgroundColor: bgColor,
                  border: `1px solid ${borderColor}`,
                  color: textColor,
                  boxShadow: activeStrength > 0.01 ? `0 0 20px ${accent}${glowAlpha}` : 'none',
                  opacity: pillIn,
                  transform:
                    pillIn === 1
                      ? 'none'
                      : `translateY(${Math.round(interpolate(pillIn, [0, 1], [10, 0]))}px)`,
                }}
              >
                <span style={{ color: dotColor }}>●</span> {beat.label}
                <span
                  style={{
                    position: 'absolute',
                    left: 0,
                    bottom: 0,
                    height: 2,
                    width: `${beatProgress}%`,
                    backgroundColor: accent,
                    opacity: activeStrength * 0.85,
                    pointerEvents: 'none',
                  }}
                />
              </span>
            );
          })}
        </div>
      </div>
    </AbsoluteFill>
  );
};
