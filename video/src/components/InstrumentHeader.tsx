import React from 'react';
import { interpolate, interpolateColors, useCurrentFrame } from 'remotion';
import { ALL_LED_ACCENTS, FONT_SANS, MODULES, ModuleId, RADIUS, UI_COLORS } from '../brand';
import {
  CANVAS_WIDTH,
  DOCK_END,
  DOCK_HEIGHT,
  DOCK_START,
  DOCK_TOP,
  EASE_OUT,
  HERO_TOP,
  MEET_FROM,
  MORPH_DURATION,
  OUTRO_FROM,
  STAGE_LEFT,
  STAGE_WIDTH,
  UNDOCK_END,
  UNDOCK_START,
} from '../timeline';
import { DotMatrix } from './DotMatrix';
import { SlotFlip } from './SlotFlip';

const MODULE_BADGES = ['/suite', '/chat', '/meet', '/suite'] as const;
const SERIAL_CODES = [
  MODULES.kerm.code,
  MODULES.chat.code,
  MODULES.meet.code,
  MODULES.kerm.code,
] as const;
const TAGLINES = [
  MODULES.kerm.tagline,
  MODULES.chat.tagline,
  MODULES.meet.tagline,
  MODULES.kerm.tagline,
] as const;

interface MorphState {
  moduleId: ModuleId;
  fromModuleId?: ModuleId;
  morphStartFrame: number;
}

function resolveMorphState(frame: number): MorphState {
  if (frame < DOCK_START) {
    return { moduleId: 'kerm', morphStartFrame: 0 };
  }
  if (frame < MEET_FROM) {
    return { moduleId: 'chat', fromModuleId: 'kerm', morphStartFrame: DOCK_START };
  }
  if (frame < OUTRO_FROM) {
    return { moduleId: 'meet', fromModuleId: 'chat', morphStartFrame: MEET_FROM };
  }
  return { moduleId: 'kerm', fromModuleId: 'meet', morphStartFrame: OUTRO_FROM };
}

export const InstrumentHeader: React.FC = () => {
  const frame = useCurrentFrame();

  // 0 = centered hero mode, 1 = top-left docked header mode
  const dockIn = interpolate(frame, [DOCK_START, DOCK_END], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const undockOut = interpolate(frame, [UNDOCK_START, UNDOCK_END], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const dock = dockIn * (1 - undockOut);

  // Continuous mechanical slot index: 0 (/suite) -> 1 (/chat) -> 2 (/meet) -> 3 (/suite)
  const slotStep1 = interpolate(frame, [DOCK_START, DOCK_END], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const slotStep2 = interpolate(frame, [MEET_FROM, MEET_FROM + MORPH_DURATION], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const slotStep3 = interpolate(frame, [OUTRO_FROM, OUTRO_FROM + MORPH_DURATION], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const slotIndex = slotStep1 + slotStep2 + slotStep3;

  const accentStops = [
    0,
    DOCK_START,
    DOCK_END,
    MEET_FROM,
    MEET_FROM + MORPH_DURATION,
    OUTRO_FROM,
    OUTRO_FROM + MORPH_DURATION,
  ];
  const activeAccent = interpolateColors(frame, accentStops, [
    MODULES.kerm.accent,
    MODULES.kerm.accent,
    MODULES.chat.accent,
    MODULES.chat.accent,
    MODULES.meet.accent,
    MODULES.meet.accent,
    MODULES.kerm.accent,
  ]);
  const badgeBg = interpolateColors(frame, accentStops, [
    'rgba(192, 132, 252, 0.12)',
    'rgba(192, 132, 252, 0.12)',
    'rgba(56, 189, 248, 0.12)',
    'rgba(56, 189, 248, 0.12)',
    'rgba(52, 211, 153, 0.12)',
    'rgba(52, 211, 153, 0.12)',
    'rgba(192, 132, 252, 0.12)',
  ]);
  const badgeBorder = interpolateColors(frame, accentStops, [
    'rgba(192, 132, 252, 0.34)',
    'rgba(192, 132, 252, 0.34)',
    'rgba(56, 189, 248, 0.34)',
    'rgba(56, 189, 248, 0.34)',
    'rgba(52, 211, 153, 0.34)',
    'rgba(52, 211, 153, 0.34)',
    'rgba(192, 132, 252, 0.34)',
  ]);

  const morph = resolveMorphState(frame);

  // Geometry interpolation (zero blur, native SVG & typography sizes)
  // True mathematical centering at dock=0 (50% with translateX(-50%)) smoothly to left=STAGE_LEFT at dock=1
  const left = interpolate(dock, [0, 1], [CANVAS_WIDTH / 2, STAGE_LEFT]);
  const translateXPct = -50 * (1 - dock);
  const top = interpolate(dock, [0, 1], [HERO_TOP, DOCK_TOP]);
  const matrixSize = interpolate(dock, [0, 1], [148, DOCK_HEIGHT]);
  const lockupGap = interpolate(dock, [0, 1], [38, 16]);
  const wordmarkSize = interpolate(dock, [0, 1], [84, 34]);
  const wordmarkBadgeGap = interpolate(dock, [0, 1], [18, 12]);
  const badgeFontSize = interpolate(dock, [0, 1], [20, 17]);
  const badgeSlotHeight = interpolate(dock, [0, 1], [26, 22]);
  const badgePadV = interpolate(dock, [0, 1], [6, 4]);
  const badgePadH = interpolate(dock, [0, 1], [14, 11]);
  const badgeMarginTop = interpolate(dock, [0, 1], [10, 2]);

  // Hero 9-LED hardware rail visibility (fully visible at frame 0, collapses cleanly on dock)
  const heroRailOpacity = interpolate(dock, [0, 0.45], [1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const heroRailHeight = interpolate(dock, [0, 0.55], [26, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const heroRailMarginTop = interpolate(dock, [0, 0.55], [18, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  // Docked right metadata (tagline + serial badge + subtle bottom hairline)
  const dockedMetaOpacity = interpolate(dock, [0.45, 1], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  // Single clean discrete active-LED step across the 9 hardware LEDs (no wobble)
  const activeLedIdx = Math.floor(frame / 14) % ALL_LED_ACCENTS.length;

  return (
    <div
      style={{
        position: 'absolute',
        inset: 0,
        pointerEvents: 'none',
        zIndex: 20,
      }}
    >
      {/* Persistent Brand Lockup (docks smoothly between Center Hero and Top-Left) */}
      <div
        style={{
          position: 'absolute',
          left,
          top,
          transform: translateXPct === 0 ? 'none' : `translateX(${translateXPct}%)`,
          display: 'flex',
          alignItems: 'center',
          gap: lockupGap,
        }}
      >
        <DotMatrix
          moduleId={morph.moduleId}
          fromModuleId={morph.fromModuleId}
          morphStartFrame={morph.morphStartFrame}
          size={matrixSize}
        />

        <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: wordmarkBadgeGap }}>
            <span
              style={{
                fontFamily: FONT_SANS,
                fontSize: wordmarkSize,
                fontWeight: 700,
                color: UI_COLORS.primary,
                letterSpacing: '-0.045em',
                lineHeight: 0.95,
              }}
            >
              kerm
            </span>

            <div
              style={{
                backgroundColor: badgeBg,
                border: `1px solid ${badgeBorder}`,
                padding: `${badgePadV}px ${badgePadH}px`,
                borderRadius: RADIUS.badge,
                marginTop: badgeMarginTop,
                display: 'inline-flex',
                alignItems: 'center',
              }}
            >
              <SlotFlip
                items={MODULE_BADGES}
                index={slotIndex}
                itemHeight={badgeSlotHeight}
                align="center"
                style={{
                  fontSize: badgeFontSize,
                  fontWeight: 600,
                  color: activeAccent,
                  letterSpacing: '0.02em',
                }}
              />
            </div>
          </div>

          {/* Hero-only 9-LED hardware mode rail + serial code */}
          {heroRailOpacity > 0.001 && (
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 10,
                height: heroRailHeight,
                marginTop: heroRailMarginTop,
                opacity: heroRailOpacity,
                overflow: 'hidden',
              }}
            >
              {ALL_LED_ACCENTS.map((color, idx) => {
                const isActive = idx === activeLedIdx;
                return (
                  <div
                    key={color}
                    style={{
                      width: 8,
                      height: 8,
                      borderRadius: 99,
                      backgroundColor: color,
                      opacity: isActive ? 1 : 0.42,
                      boxShadow: isActive ? `0 0 8px ${color}` : 'none',
                    }}
                  />
                );
              })}
              <div
                style={{
                  width: 1,
                  height: 12,
                  backgroundColor: UI_COLORS.borderSubtle,
                  marginLeft: 4,
                  marginRight: 2,
                }}
              />
              <SlotFlip
                items={SERIAL_CODES}
                index={slotIndex}
                itemHeight={18}
                style={{
                  fontSize: 14,
                  fontWeight: 600,
                  color: UI_COLORS.muted,
                  letterSpacing: '0.1em',
                }}
              />
            </div>
          )}
        </div>
      </div>

      {/* Docked Right-Aligned Module Tagline + Serial Code (aligned to 1480px stage) */}
      {dockedMetaOpacity > 0.001 && (
        <div
          style={{
            position: 'absolute',
            left: STAGE_LEFT,
            top: DOCK_TOP,
            width: STAGE_WIDTH,
            height: DOCK_HEIGHT,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'flex-end',
            gap: 16,
            opacity: dockedMetaOpacity,
          }}
        >
          <SlotFlip
            items={TAGLINES}
            index={slotIndex}
            itemHeight={26}
            align="right"
            style={{
              fontFamily: FONT_SANS,
              fontSize: 17,
              fontWeight: 500,
              color: UI_COLORS.secondary,
              letterSpacing: '-0.01em',
            }}
          />
          <div
            style={{
              padding: '4px 10px',
              borderRadius: RADIUS.badge,
              backgroundColor: 'rgba(255,255,255,0.03)',
              border: `1px solid ${UI_COLORS.borderSubtle}`,
              display: 'inline-flex',
              alignItems: 'center',
            }}
          >
            <SlotFlip
              items={SERIAL_CODES}
              index={slotIndex}
              itemHeight={16}
              align="center"
              style={{
                fontSize: 12,
                fontWeight: 600,
                color: UI_COLORS.muted,
                letterSpacing: '0.1em',
              }}
            />
          </div>
        </div>
      )}
    </div>
  );
};
