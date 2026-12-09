import React from 'react';
import { interpolate, interpolateColors, spring, useCurrentFrame, useVideoConfig } from 'remotion';
import { MODULES, ModuleId } from '../brand';

interface DotMatrixProps {
  moduleId: ModuleId;
  fromModuleId?: ModuleId;
  morphStartFrame?: number;
  size?: number;
  staggerStartFrame?: number;
  audioPulse?: boolean;
  dimColor?: string;
  fgColor?: string;
}

const DIM = '#2E2E3E';
const FG = '#F4F4F7';

function dotColor(val: number, accent: string, fg: string, dim: string): string {
  if (val === 2) return accent;
  if (val === 1) return fg;
  return dim;
}

function dotRadius(val: number): number {
  return val === 0 ? 1.65 : 3.7;
}

export const DotMatrix: React.FC<DotMatrixProps> = ({
  moduleId,
  fromModuleId,
  morphStartFrame = 0,
  size = 180,
  staggerStartFrame,
  audioPulse = false,
  dimColor = DIM,
  fgColor = FG,
}) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const target = MODULES[moduleId];
  const source = fromModuleId ? MODULES[fromModuleId] : target;

  const step = 11;
  const pad = 8;
  const box = pad * 2 + step * 6;

  return (
    <svg width={size} height={size} viewBox={`0 0 ${box} ${box}`} fill="none">
      {target.matrix.map((row, r) =>
        row.map((toVal, c) => {
          const fromVal = source.matrix[r][c];
          const diag = r + c;

          let progress = 1;
          if (fromModuleId && fromModuleId !== moduleId) {
            progress = spring({
              frame: frame - morphStartFrame - diag * 1.4,
              fps,
              config: { damping: 14, stiffness: 160, mass: 0.7 },
            });
          }

          let scale = 1;
          if (staggerStartFrame !== undefined) {
            const ignition = spring({
              frame: frame - staggerStartFrame - diag * 2.2,
              fps,
              config: { damping: 13, stiffness: 180, mass: 0.6 },
            });
            scale = toVal === 0 ? interpolate(ignition, [0, 1], [0.2, 1]) : ignition;
          }

          const rFrom = dotRadius(fromVal);
          const rTo = dotRadius(toVal);
          let radius = interpolate(progress, [0, 1], [rFrom, rTo]) * scale;

          if (audioPulse && toVal > 0) {
            const wave = Math.sin(frame * 0.28 + c * 1.1 + r * 0.35);
            radius *= 1 + wave * (toVal === 2 ? 0.14 : 0.08);
          }

          const cFrom = dotColor(fromVal, source.accent, fgColor, dimColor);
          const cTo = dotColor(toVal, target.accent, fgColor, dimColor);
          const fill = interpolateColors(progress, [0, 1], [cFrom, cTo]);

          const cx = pad + c * step;
          const cy = pad + r * step;

          return (
            <g key={`${r}-${c}`}>
              {toVal === 2 && progress > 0.5 && (
                <circle
                  cx={cx}
                  cy={cy}
                  r={radius * 1.85}
                  fill={target.accent}
                  opacity={0.18 * progress}
                />
              )}
              <circle cx={cx} cy={cy} r={Math.max(0, radius)} fill={fill} />
            </g>
          );
        }),
      )}
    </svg>
  );
};
