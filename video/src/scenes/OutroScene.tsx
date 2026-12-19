import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { FONT_MONO, FONT_SANS, FUTURE_MODULES, MODULES, UI_COLORS } from '../brand';
import { DotMatrix } from '../components/DotMatrix';
import {
  EASE_OUT,
  HERO_TOP,
  OUTRO_UNDOCK_LOCAL_END,
  OUTRO_UNDOCK_LOCAL_START,
  STAGE_HEIGHT,
  STAGE_TOP,
} from '../timeline';

const P1_EXIT_START = OUTRO_UNDOCK_LOCAL_START - 6;
const P1_EXIT_END = OUTRO_UNDOCK_LOCAL_START + 24;
const P1_UNMOUNT = P1_EXIT_END + 4;
const P2_MOUNT = P1_EXIT_END - 4;
const P2_ENTER_START = P1_EXIT_END;
const P2_ENTER_END = OUTRO_UNDOCK_LOCAL_END + 14;
const P2_CMD_START = OUTRO_UNDOCK_LOCAL_END;
const P2_FOOTER_START = OUTRO_UNDOCK_LOCAL_END + 24;

export const OutroScene: React.FC = () => {
  const frame = useCurrentFrame();

  // Phase 1 (0..226): Future kSuite modules grid underneath docked InstrumentHeader
  // Phase 2 (222..432): Editorial CLI commands & footer below undocked InstrumentHeader
  const p1Enter = interpolate(frame, [0, 26], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const p1Exit = interpolate(frame, [P1_EXIT_START, P1_EXIT_END], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const phase1Opacity = p1Enter * (1 - p1Exit);
  const phase1Y = interpolate(p1Exit, [0, 1], [0, -24]);

  const p2Enter = interpolate(frame, [P2_ENTER_START, P2_ENTER_END], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const phase2Y = interpolate(p2Enter, [0, 1], [18, 0]);

  return (
    <AbsoluteFill style={{ overflow: 'hidden' }}>
      {/* Phase 1: Maybe Coming Soon grid (centered cleanly inside stage below docked header) */}
      {frame < P1_UNMOUNT && (
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            top: STAGE_TOP,
            height: STAGE_HEIGHT + 64,
            opacity: phase1Opacity,
            transform: phase1Y === 0 ? 'none' : `translateY(${phase1Y}px)`,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 48,
            zIndex: 1,
          }}
        >
          <div style={{ textAlign: 'center' }}>
            <div
              style={{
                fontFamily: FONT_MONO,
                fontSize: 15,
                letterSpacing: '0.16em',
                color: UI_COLORS.muted,
                textTransform: 'uppercase',
              }}
            >
              The rest of kSuite
            </div>
            <div
              style={{
                fontFamily: FONT_SANS,
                fontSize: 52,
                fontWeight: 700,
                color: UI_COLORS.primary,
                letterSpacing: '-0.03em',
                marginTop: 8,
              }}
            >
              Maybe Coming Soon™
            </div>
            <div
              style={{
                fontFamily: FONT_MONO,
                fontSize: 16,
                color: UI_COLORS.muted,
                marginTop: 8,
              }}
            >
              powered by AI agents &amp; relentless human refactoring
            </div>
          </div>

          <div style={{ display: 'flex', gap: 22, alignItems: 'center', justifyContent: 'center' }}>
            {FUTURE_MODULES.map((id, idx) => {
              const m = MODULES[id];
              const pop = interpolate(frame, [14 + idx * 7, 44 + idx * 7], [0, 1], {
                extrapolateLeft: 'clamp',
                extrapolateRight: 'clamp',
                easing: EASE_OUT,
              });
              return (
                <div
                  key={id}
                  style={{
                    width: 176,
                    padding: '24px 16px',
                    borderRadius: 12,
                    backgroundColor: '#12121A',
                    border: `1px solid ${m.accent}44`,
                    boxShadow: '0 16px 36px rgba(0,0,0,0.45)',
                    display: 'flex',
                    flexDirection: 'column',
                    alignItems: 'center',
                    gap: 16,
                    opacity: pop,
                    transform:
                      pop === 1 ? 'none' : `translateY(${interpolate(pop, [0, 1], [24, 0])}px)`,
                  }}
                >
                  <DotMatrix moduleId={id} size={94} staggerStartFrame={18 + idx * 7} />
                  <div style={{ textAlign: 'center' }}>
                    <div style={{ fontFamily: FONT_MONO, fontSize: 16, fontWeight: 600 }}>
                      <span style={{ color: UI_COLORS.secondary }}>kerm-</span>
                      <span style={{ color: m.accent }}>{id}</span>
                    </div>
                    <div
                      style={{
                        fontFamily: FONT_MONO,
                        fontSize: 12,
                        color: UI_COLORS.muted,
                        marginTop: 4,
                      }}
                    >
                      {m.code}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Phase 2: CLI quick-start commands & editorial footer below undocked InstrumentHeader */}
      {frame >= P2_MOUNT && (
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            top: HERO_TOP + 186,
            opacity: p2Enter,
            transform: phase2Y === 0 ? 'none' : `translateY(${phase2Y}px)`,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            gap: 28,
            zIndex: 2,
          }}
        >
          {/* Crisp 1px horizontal technical hairline */}
          <div
            style={{
              width: 500,
              height: 1,
              backgroundColor: UI_COLORS.borderSubtle,
              marginBottom: 6,
            }}
          />

          {/* Staggered CLI quick-start commands */}
          <div style={{ display: 'flex', gap: 16, fontFamily: FONT_MONO, fontSize: 17 }}>
            {[
              { cmd: 'cargo run -p kerm-chat', color: MODULES.chat.accent },
              { cmd: 'cargo run -p kerm-meet', color: MODULES.meet.accent },
            ].map((item, idx) => {
              const cIn = interpolate(
                frame,
                [P2_CMD_START + idx * 10, P2_CMD_START + 26 + idx * 10],
                [0, 1],
                {
                extrapolateLeft: 'clamp',
                extrapolateRight: 'clamp',
                easing: EASE_OUT,
              });
              return (
                <div
                  key={item.cmd}
                  style={{
                    padding: '12px 22px',
                    borderRadius: 6,
                    backgroundColor: '#12121A',
                    border: `1px solid ${item.color}55`,
                    color: UI_COLORS.primary,
                    opacity: cIn,
                    transform:
                      cIn === 1 ? 'none' : `translateY(${interpolate(cIn, [0, 1], [12, 0])}px)`,
                  }}
                >
                  <span style={{ color: item.color }}>$</span> {item.cmd}
                </div>
              );
            })}
          </div>

          <div
            style={{
              fontFamily: FONT_MONO,
              fontSize: 15,
              color: UI_COLORS.muted,
              letterSpacing: '0.04em',
              opacity: interpolate(frame, [P2_FOOTER_START, P2_FOOTER_START + 28], [0, 1], {
                extrapolateLeft: 'clamp',
                extrapolateRight: 'clamp',
                easing: EASE_OUT,
              }),
            }}
          >
            100% vibe-coded · zero-panic Rust · MIT / Apache-2.0
          </div>
        </div>
      )}
    </AbsoluteFill>
  );
};
