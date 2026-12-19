import React from 'react';
import { AbsoluteFill, Easing, interpolate, useCurrentFrame } from 'remotion';
import { ALL_LED_ACCENTS, FONT_MONO, FONT_SANS, MODULES, UI_COLORS } from '../brand';
import { DotMatrix } from '../components/DotMatrix';

const EASE_OUT = Easing.bezier(0.22, 1, 0.36, 1);

export const IntroScene: React.FC = () => {
  const frame = useCurrentFrame();

  // Total: 180 frames = 3.0s @ 60fps.
  // Frame 0 is a complete, crisp Hero Poster Frame; subtle kinetic motion runs through 0..148,
  // followed by a smooth exit glide + crossfade across 148..178 (24-frame overlap with ChatScene).
  const exitProgress = interpolate(frame, [148, 178], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const fadeOut = 1 - exitProgress;
  const exitY = interpolate(exitProgress, [0, 1], [0, -24]);

  // Subtle ambient glow breathing (0.85 -> 1.0 -> 0.85) and gentle micro-lift before exit
  const breathWave = Math.sin((Math.min(frame, 148) / 148) * Math.PI);
  const glowOpacity = (0.85 + 0.15 * breathWave) * fadeOut;
  const breathY = -4 * breathWave;
  const lockupY = breathY + exitY;

  // Smooth traveling LED highlight wave across the 9 module LEDs (all LEDs stay fully visible at frame 0)
  const wavePos = ((frame * 0.09) % 12) - 1.5;

  return (
    <AbsoluteFill
      style={{
        justifyContent: 'center',
        alignItems: 'center',
        opacity: fadeOut,
        overflow: 'hidden',
      }}
    >
      {/* Ambient violet glow */}
      <div
        style={{
          position: 'absolute',
          width: 780,
          height: 780,
          borderRadius: 999,
          background: `radial-gradient(circle, ${MODULES.kerm.accent}28 0%, transparent 66%)`,
          filter: 'blur(32px)',
          opacity: glowOpacity,
        }}
      />

      {/* Center hero lockup */}
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          transform: lockupY === 0 ? 'none' : `translateY(${lockupY}px)`,
          zIndex: 1,
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 44,
          }}
        >
          <DotMatrix moduleId="kerm" size={168} />

          <div style={{ width: 430 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 18 }}>
              <span
                style={{
                  fontFamily: FONT_SANS,
                  fontSize: 92,
                  fontWeight: 700,
                  color: UI_COLORS.primary,
                  letterSpacing: '-0.045em',
                  lineHeight: 0.95,
                }}
              >
                kerm
              </span>
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 18,
                  fontWeight: 600,
                  letterSpacing: '0.14em',
                  color: UI_COLORS.secondary,
                  backgroundColor: '#1B1B26',
                  border: `1px solid ${UI_COLORS.borderSubtle}`,
                  padding: '6px 14px',
                  borderRadius: 8,
                  marginTop: 12,
                }}
              >
                SUITE
              </span>
            </div>

            {/* 9 Module LED strip + KRM-00 */}
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginTop: 18 }}>
              {ALL_LED_ACCENTS.map((color, idx) => {
                const dist = Math.abs(idx - wavePos);
                const boost = Math.max(0, 1 - dist / 1.8);
                const ledScale = 1 + boost * 0.36;
                const glowRadius = 12 + boost * 10;
                return (
                  <div
                    key={color}
                    style={{
                      width: 9,
                      height: 9,
                      borderRadius: 99,
                      backgroundColor: color,
                      transform: ledScale === 1 ? 'none' : `scale(${ledScale})`,
                      boxShadow: `0 0 ${glowRadius}px ${color}`,
                    }}
                  />
                );
              })}
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 15,
                  color: UI_COLORS.muted,
                  marginLeft: 10,
                  letterSpacing: '0.08em',
                }}
              >
                KRM-00
              </span>
            </div>
          </div>
        </div>

        {/* Tagline + capability pills */}
        <div
          style={{
            marginTop: 52,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            gap: 18,
          }}
        >
          <div
            style={{
              fontFamily: FONT_SANS,
              fontSize: 34,
              fontWeight: 500,
              color: UI_COLORS.secondary,
              letterSpacing: '-0.02em',
            }}
          >
            kSuite. <span style={{ color: MODULES.kerm.accent }}>In your terminal.</span>
          </div>
          <div
            style={{
              display: 'flex',
              gap: 12,
              fontFamily: FONT_MONO,
              fontSize: 14,
              color: UI_COLORS.muted,
            }}
          >
            {['Pure Rust', 'Modular TUI', 'Keyboard-First'].map((pill) => (
              <span
                key={pill}
                style={{
                  padding: '6px 14px',
                  borderRadius: 99,
                  backgroundColor: 'rgba(255,255,255,0.04)',
                  border: `1px solid ${UI_COLORS.borderSubtle}`,
                }}
              >
                {pill}
              </span>
            ))}
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};
