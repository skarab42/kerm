import React from 'react';
import { interpolate, interpolateColors, useCurrentFrame } from 'remotion';
import { FONT_MONO, UI_COLORS } from '../brand';
import { EASE_OUT, RAIL_HEIGHT, RAIL_TOP, STAGE_LEFT, STAGE_WIDTH } from '../timeline';

export interface IndexRailBeat {
  readonly num: string;
  readonly label: string;
  readonly start: number;
  readonly end: number;
}

export interface HardwareIndexRailProps {
  beats: readonly IndexRailBeat[];
  accent: string;
  accentRgb: string;
  opacity: number;
}

export const HardwareIndexRail: React.FC<HardwareIndexRailProps> = ({
  beats,
  accent,
  accentRgb,
  opacity,
}) => {
  const frame = useCurrentFrame();

  return (
    <div
      style={{
        position: 'absolute',
        left: STAGE_LEFT,
        top: RAIL_TOP,
        width: STAGE_WIDTH,
        height: RAIL_HEIGHT,
        boxSizing: 'border-box',
        display: 'flex',
        borderTop: `1px solid ${UI_COLORS.borderSubtle}`,
        fontFamily: FONT_MONO,
        fontSize: 14,
        opacity,
      }}
    >
      {beats.map((beat, idx) => {
        const enterStrength =
          idx === 0
            ? 1
            : interpolate(frame, [beat.start - 5, beat.start + 5], [0, 1], {
                extrapolateLeft: 'clamp',
                extrapolateRight: 'clamp',
                easing: EASE_OUT,
              });
        const exitStrength =
          idx === beats.length - 1
            ? 1
            : interpolate(frame, [beat.end - 5, beat.end + 5], [1, 0], {
                extrapolateLeft: 'clamp',
                extrapolateRight: 'clamp',
                easing: EASE_OUT,
              });
        const activeStrength = Math.min(enterStrength, exitStrength);
        const beatProgress = interpolate(frame, [beat.start, beat.end], [0, 100], {
          extrapolateLeft: 'clamp',
          extrapolateRight: 'clamp',
        });

        const numColor = interpolateColors(activeStrength, [0, 1], [UI_COLORS.muted, accent]);
        const labelColor = interpolateColors(
          activeStrength,
          [0, 1],
          [UI_COLORS.muted, UI_COLORS.primary],
        );

        return (
          <div
            key={beat.num}
            style={{
              flex: 1,
              height: '100%',
              position: 'relative',
              paddingLeft: idx === 0 ? 0 : 16,
              paddingRight: 16,
              borderLeft: idx === 0 ? 'none' : `1px solid ${UI_COLORS.borderSubtle}`,
              display: 'flex',
              alignItems: 'center',
              gap: 10,
              backgroundColor:
                activeStrength > 0.01
                  ? `rgba(${accentRgb}, ${(activeStrength * 0.05).toFixed(4)})`
                  : 'transparent',
            }}
          >
            {/* Crisp 2px active accent indicator bar along the top hairline */}
            <div
              style={{
                position: 'absolute',
                left: 0,
                top: -1,
                height: 2,
                width: `${beatProgress}%`,
                backgroundColor: accent,
                opacity: activeStrength,
              }}
            />
            <span style={{ color: numColor, fontWeight: 700, letterSpacing: '0.06em' }}>
              {beat.num}
            </span>
            <span style={{ color: labelColor, fontWeight: activeStrength > 0.5 ? 600 : 400 }}>
              {beat.label}
            </span>
          </div>
        );
      })}
    </div>
  );
};
