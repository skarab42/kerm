import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { FONT_MONO, FONT_SANS, MODULES, UI_COLORS } from '../brand';
import {
  DOCK_START,
  EASE_OUT,
  HERO_HAIRLINE_WIDTH,
  HERO_TOP,
  STAGE_HEIGHT,
  STAGE_LEFT,
  STAGE_TOP,
  STAGE_WIDTH,
} from '../timeline';

const SPECS = ['Pure Rust', 'Modular TUI', 'Keyboard-First'] as const;

export const IntroScene: React.FC = () => {
  const frame = useCurrentFrame();

  // Frame 0 is 100% crisp and still (zero wobble, zero blur blobs).
  // Copy recedes cleanly with opacity + vertical mask clip as InstrumentHeader docks (120..146).
  const recede = interpolate(frame, [DOCK_START, DOCK_START + 26], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const copyOpacity = 1 - recede;
  const clipBottomPct = recede * 100;
  const hairlineScaleX = 1 - recede;

  return (
    <AbsoluteFill style={{ overflow: 'hidden', pointerEvents: 'none' }}>
      {/* Crisp 1px architectural corner ticks aligned to the 1480px instrument stage */}
      <div
        style={{
          position: 'absolute',
          left: STAGE_LEFT,
          top: STAGE_TOP,
          width: STAGE_WIDTH,
          height: STAGE_HEIGHT,
          opacity: copyOpacity * 0.45,
        }}
      >
        {/* Top-left tick */}
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            width: 24,
            height: 1,
            backgroundColor: UI_COLORS.borderSubtle,
          }}
        />
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            width: 1,
            height: 24,
            backgroundColor: UI_COLORS.borderSubtle,
          }}
        />
        {/* Top-right tick */}
        <div
          style={{
            position: 'absolute',
            top: 0,
            right: 0,
            width: 24,
            height: 1,
            backgroundColor: UI_COLORS.borderSubtle,
          }}
        />
        <div
          style={{
            position: 'absolute',
            top: 0,
            right: 0,
            width: 1,
            height: 24,
            backgroundColor: UI_COLORS.borderSubtle,
          }}
        />
        {/* Bottom-left tick */}
        <div
          style={{
            position: 'absolute',
            bottom: 0,
            left: 0,
            width: 24,
            height: 1,
            backgroundColor: UI_COLORS.borderSubtle,
          }}
        />
        <div
          style={{
            position: 'absolute',
            bottom: 0,
            left: 0,
            width: 1,
            height: 24,
            backgroundColor: UI_COLORS.borderSubtle,
          }}
        />
        {/* Bottom-right tick */}
        <div
          style={{
            position: 'absolute',
            bottom: 0,
            right: 0,
            width: 24,
            height: 1,
            backgroundColor: UI_COLORS.borderSubtle,
          }}
        />
        <div
          style={{
            position: 'absolute',
            bottom: 0,
            right: 0,
            width: 1,
            height: 24,
            backgroundColor: UI_COLORS.borderSubtle,
          }}
        />
      </div>

      {/* Crisp tagline & minimal mono hardware specs positioned cleanly below InstrumentHeader */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: HERO_TOP + 186,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          opacity: copyOpacity,
        }}
      >
        {/* 1px horizontal technical hairline */}
        <div
          style={{
            width: HERO_HAIRLINE_WIDTH,
            height: 1,
            backgroundColor: UI_COLORS.borderSubtle,
            marginBottom: 34,
            transform: hairlineScaleX === 1 ? 'none' : `scaleX(${hairlineScaleX})`,
          }}
        />

        <div
          style={{
            clipPath: clipBottomPct === 0 ? 'none' : `inset(0 0 ${clipBottomPct}% 0)`,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            gap: 20,
          }}
        >
          <div
            style={{
              fontFamily: FONT_SANS,
              fontSize: 36,
              fontWeight: 500,
              color: UI_COLORS.secondary,
              letterSpacing: '-0.02em',
              lineHeight: 1.15,
            }}
          >
            kSuite. <span style={{ color: MODULES.kerm.accent }}>In your terminal.</span>
          </div>

          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 18,
              fontFamily: FONT_MONO,
              fontSize: 14,
              color: UI_COLORS.muted,
              letterSpacing: '0.06em',
              textTransform: 'uppercase',
            }}
          >
            {SPECS.map((spec, idx) => (
              <React.Fragment key={spec}>
                {idx > 0 && (
                  <span style={{ color: UI_COLORS.borderSubtle, userSelect: 'none' }}>·</span>
                )}
                <span>{spec}</span>
              </React.Fragment>
            ))}
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};
