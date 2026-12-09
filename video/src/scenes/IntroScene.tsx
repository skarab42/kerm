import React from 'react';
import { AbsoluteFill, Easing, interpolate, spring, useCurrentFrame, useVideoConfig } from 'remotion';
import { ALL_LED_ACCENTS, FONT_MONO, FONT_SANS, MODULES } from '../brand';
import { DotMatrix } from '../components/DotMatrix';

const EASE_OUT = Easing.bezier(0.22, 1, 0.36, 1);

export const IntroScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const shiftX = interpolate(frame, [64, 108], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });

  const wordmarkIn = interpolate(frame, [76, 114], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });

  const taglineIn = interpolate(frame, [122, 162], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });

  // Smooth exit glide + crossfade (276..312)
  const exitProgress = interpolate(frame, [276, 310], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const fadeOut = 1 - exitProgress;
  const exitY = interpolate(exitProgress, [0, 1], [0, -24]);

  const glowOpacity = interpolate(frame, [0, 40, 276, 310], [0, 1, 1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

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
          transform: exitY === 0 ? 'none' : `translateY(${exitY}px)`,
          zIndex: 1,
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: interpolate(shiftX, [0, 1], [0, 44]),
          }}
        >
          <div style={{ transform: shiftX === 1 ? 'none' : `scale(${interpolate(shiftX, [0, 1], [1.18, 1])})` }}>
            <DotMatrix moduleId="kerm" size={168} staggerStartFrame={12} />
          </div>

          <div
            style={{
              width: interpolate(shiftX, [0, 1], [0, 430]),
              overflow: 'hidden',
              opacity: wordmarkIn,
              transform: wordmarkIn === 1 ? 'none' : `translateX(${interpolate(wordmarkIn, [0, 1], [-22, 0])}px)`,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 18 }}>
              <span
                style={{
                  fontFamily: FONT_SANS,
                  fontSize: 92,
                  fontWeight: 700,
                  color: '#F4F4F7',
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
                  color: '#9898AE',
                  backgroundColor: '#1B1B26',
                  border: '1px solid rgba(255,255,255,0.09)',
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
                const ledSpring = spring({
                  frame: frame - 96 - idx * 3,
                  fps,
                  config: { damping: 16, stiffness: 180 },
                });
                return (
                  <div
                    key={color}
                    style={{
                      width: 9,
                      height: 9,
                      borderRadius: 99,
                      backgroundColor: color,
                      transform: `scale(${ledSpring})`,
                      boxShadow: `0 0 12px ${color}`,
                    }}
                  />
                );
              })}
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 15,
                  color: '#7C7C94',
                  marginLeft: 10,
                  letterSpacing: '0.08em',
                }}
              >
                KRM-00
              </span>
            </div>
          </div>
        </div>

        {/* Kinetic Tagline + staggered pills */}
        <div
          style={{
            marginTop: 52,
            opacity: taglineIn,
            transform: taglineIn === 1 ? 'none' : `translateY(${interpolate(taglineIn, [0, 1], [18, 0])}px)`,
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
              color: '#D6D6E4',
              letterSpacing: '-0.02em',
            }}
          >
            kSuite. <span style={{ color: MODULES.kerm.accent }}>In your terminal.</span>
          </div>
          <div style={{ display: 'flex', gap: 12, fontFamily: FONT_MONO, fontSize: 14, color: '#8E8EA6' }}>
            {['Pure Rust', 'Charm Frameless', 'Keyboard-First'].map((pill, idx) => {
              const pIn = interpolate(frame, [145 + idx * 8, 170 + idx * 8], [0, 1], {
                extrapolateLeft: 'clamp',
                extrapolateRight: 'clamp',
                easing: EASE_OUT,
              });
              return (
                <span
                  key={pill}
                  style={{
                    padding: '6px 14px',
                    borderRadius: 99,
                    backgroundColor: 'rgba(255,255,255,0.04)',
                    border: '1px solid rgba(255,255,255,0.08)',
                    opacity: pIn,
                    transform: pIn === 1 ? 'none' : `translateY(${interpolate(pIn, [0, 1], [10, 0])}px)`,
                  }}
                >
                  {pill}
                </span>
              );
            })}
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};
