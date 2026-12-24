import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { FONT_MONO, FONT_SANS, FUTURE_MODULES, MODULES, RADIUS, UI_COLORS } from '../brand';
import { DotMatrix } from '../components/DotMatrix';
import {
  EASE_OUT,
  HERO_HAIRLINE_WIDTH,
  HERO_TOP,
  OUTRO_UNDOCK_LOCAL_END,
  OUTRO_UNDOCK_LOCAL_START,
  RAIL_HEIGHT,
  STAGE_GAP,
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
            height: STAGE_HEIGHT + STAGE_GAP + RAIL_HEIGHT,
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
                    borderRadius: RADIUS.card,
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

      {/* Phase 2: Clean GitHub end card & editorial footer below undocked InstrumentHeader */}
      {frame >= P2_MOUNT && (() => {
        const ctaIn = interpolate(frame, [P2_CMD_START, P2_CMD_START + 26], [0, 1], {
          extrapolateLeft: 'clamp',
          extrapolateRight: 'clamp',
          easing: EASE_OUT,
        });
        const footerIn = interpolate(frame, [P2_FOOTER_START, P2_FOOTER_START + 28], [0, 1], {
          extrapolateLeft: 'clamp',
          extrapolateRight: 'clamp',
          easing: EASE_OUT,
        });

        return (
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
                width: HERO_HAIRLINE_WIDTH,
                height: 1,
                backgroundColor: UI_COLORS.borderSubtle,
                marginBottom: 6,
              }}
            />

            {/* Single focused high-contrast GitHub CTA card */}
            <div
              style={{
                padding: '16px 28px',
                borderRadius: RADIUS.card,
                backgroundColor: '#12121A',
                border: '1px solid rgba(192, 132, 252, 0.36)',
                boxShadow: '0 16px 40px rgba(0,0,0,0.45)',
                display: 'inline-flex',
                alignItems: 'center',
                gap: 14,
                opacity: ctaIn,
                transform:
                  ctaIn === 1 ? 'none' : `translateY(${interpolate(ctaIn, [0, 1], [12, 0])}px)`,
              }}
            >
              <svg
                width={22}
                height={22}
                viewBox="0 0 24 24"
                fill={UI_COLORS.secondary}
                style={{ display: 'block', flexShrink: 0 }}
              >
                <path d="M12 0.5C5.37 0.5 0 5.87 0 12.5c0 5.3 3.44 9.8 8.21 11.39.6.11.82-.26.82-.58 0-.29-.01-1.05-.02-2.06-3.34.73-4.04-1.61-4.04-1.61-.55-1.39-1.34-1.76-1.34-1.76-1.09-.75.08-.73.08-.73 1.2.09 1.84 1.24 1.84 1.24 1.07 1.83 2.81 1.3 3.5.99.11-.78.42-1.3.76-1.6-2.67-.3-5.47-1.33-5.47-5.93 0-1.31.47-2.38 1.24-3.22-.12-.3-.54-1.52.12-3.18 0 0 1.01-.32 3.3 1.23a11.5 11.5 0 0 1 6.01 0c2.29-1.55 3.3-1.23 3.3-1.23.66 1.66.24 2.88.12 3.18.77.84 1.24 1.91 1.24 3.22 0 4.61-2.81 5.62-5.48 5.92.43.37.81 1.1.81 2.22 0 1.6-.01 2.9-.01 3.29 0 .32.22.7.83.58C20.57 22.3 24 17.8 24 12.5 24 5.87 18.63 0.5 12 0.5Z" />
              </svg>
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 20,
                  fontWeight: 600,
                  color: UI_COLORS.primary,
                  letterSpacing: '-0.01em',
                }}
              >
                github.com/skarab42/kerm
              </span>
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 20,
                  fontWeight: 600,
                  color: MODULES.kerm.accent,
                }}
              >
                →
              </span>
            </div>

            {/* Clean 2-line platform & signature hierarchy */}
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 10,
                opacity: footerIn,
              }}
            >
              <div
                style={{
                  fontFamily: FONT_SANS,
                  fontSize: 16,
                  fontWeight: 500,
                  color: UI_COLORS.secondary,
                  letterSpacing: '-0.01em',
                }}
              >
                Windows · macOS · Linux &nbsp;·&nbsp; Prebuilt binaries &amp; auto-update
              </div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 14,
                  color: UI_COLORS.muted,
                  letterSpacing: '0.04em',
                }}
              >
                100% vibe-coded · zero-panic Rust · MIT / Apache-2.0
              </div>
            </div>
          </div>
        );
      })()}
    </AbsoluteFill>
  );
};
