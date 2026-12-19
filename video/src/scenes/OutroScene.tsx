import React from 'react';
import { AbsoluteFill, Easing, interpolate, spring, useCurrentFrame, useVideoConfig } from 'remotion';
import { ALL_LED_ACCENTS, FONT_MONO, FONT_SANS, FUTURE_MODULES, MODULES, UI_COLORS } from '../brand';
import { DotMatrix } from '../components/DotMatrix';

const EASE_OUT = Easing.bezier(0.22, 1, 0.36, 1);

export const OutroScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  // Phase 1 (0..226): Future kSuite modules grid with smooth glide in/out
  // Phase 2 (206..432): Final kerm lockup overlapping smoothly
  const p1Enter = interpolate(frame, [0, 28], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const p1Exit = interpolate(frame, [196, 228], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const phase1Opacity = p1Enter * (1 - p1Exit);
  const phase1Y = interpolate(p1Exit, [0, 1], [0, -28]);

  const p2Enter = interpolate(frame, [212, 252], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const phase2Y = interpolate(p2Enter, [0, 1], [26, 0]);

  const glowOpacity = interpolate(frame, [200, 250], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  return (
    <AbsoluteFill
      style={{
        justifyContent: 'center',
        alignItems: 'center',
        overflow: 'hidden',
      }}
    >
      {/* Phase 1: Maybe Coming Soon grid */}
      {frame < 232 && (
        <div
          style={{
            opacity: phase1Opacity,
            transform: phase1Y === 0 ? 'none' : `translateY(${phase1Y}px)`,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            gap: 44,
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
            <div style={{ fontFamily: FONT_MONO, fontSize: 16, color: UI_COLORS.muted, marginTop: 8 }}>
              powered by AI agents &amp; relentless human refactoring
            </div>
          </div>

          <div style={{ display: 'flex', gap: 24, alignItems: 'center', justifyContent: 'center' }}>
            {FUTURE_MODULES.map((id, idx) => {
              const m = MODULES[id];
              const pop = interpolate(frame, [16 + idx * 8, 48 + idx * 8], [0, 1], {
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
                    borderRadius: 16,
                    backgroundColor: '#12121A',
                    border: `1px solid ${m.accent}33`,
                    boxShadow: `0 16px 40px rgba(0,0,0,0.45), 0 0 36px ${m.accent}14`,
                    display: 'flex',
                    flexDirection: 'column',
                    alignItems: 'center',
                    gap: 16,
                    opacity: pop,
                    transform: pop === 1 ? 'none' : `translateY(${interpolate(pop, [0, 1], [28, 0])}px)`,
                  }}
                >
                  <DotMatrix moduleId={id} size={94} staggerStartFrame={20 + idx * 8} />
                  <div style={{ textAlign: 'center' }}>
                    <div style={{ fontFamily: FONT_MONO, fontSize: 16, fontWeight: 600 }}>
                      <span style={{ color: UI_COLORS.secondary }}>kerm-</span>
                      <span style={{ color: m.accent }}>{id}</span>
                    </div>
                    <div style={{ fontFamily: FONT_MONO, fontSize: 12, color: UI_COLORS.muted, marginTop: 4 }}>
                      {m.code}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Phase 2: Final Lockup */}
      {frame >= 208 && (
        <div
          style={{
            position: 'absolute',
            opacity: p2Enter,
            transform: phase2Y === 0 ? 'none' : `translateY(${phase2Y}px)`,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            gap: 34,
            zIndex: 2,
          }}
        >
          <div
            style={{
              position: 'absolute',
              width: 720,
              height: 720,
              borderRadius: 999,
              background: `radial-gradient(circle, ${MODULES.kerm.accent}24 0%, transparent 66%)`,
              filter: 'blur(30px)',
              opacity: glowOpacity,
              zIndex: -1,
            }}
          />

          <div style={{ display: 'flex', alignItems: 'center', gap: 38 }}>
            <DotMatrix moduleId="kerm" size={148} staggerStartFrame={218} />
            <div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 16 }}>
                <span
                  style={{
                    fontFamily: FONT_SANS,
                    fontSize: 84,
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
                    fontSize: 16,
                    fontWeight: 600,
                    letterSpacing: '0.14em',
                    color: UI_COLORS.secondary,
                    backgroundColor: '#1B1B26',
                    border: `1px solid ${UI_COLORS.borderSubtle}`,
                    padding: '6px 14px',
                    borderRadius: 8,
                    marginTop: 10,
                  }}
                >
                  SUITE
                </span>
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginTop: 16 }}>
                {ALL_LED_ACCENTS.map((c, idx) => {
                  const led = spring({
                    frame: frame - 235 - idx * 2,
                    fps,
                    config: { damping: 16, stiffness: 180 },
                  });
                  return (
                    <div
                      key={c}
                      style={{
                        width: 8,
                        height: 8,
                        borderRadius: 99,
                        backgroundColor: c,
                        transform: `scale(${led})`,
                        boxShadow: `0 0 10px ${c}`,
                      }}
                    />
                  );
                })}
                <span style={{ fontFamily: FONT_MONO, fontSize: 14, color: UI_COLORS.muted, marginLeft: 8 }}>
                  KRM-00
                </span>
              </div>
            </div>
          </div>

          {/* Staggered CLI quick-start pills */}
          <div style={{ display: 'flex', gap: 16, fontFamily: FONT_MONO, fontSize: 17 }}>
            {[
              { cmd: 'cargo run -p kerm-chat', color: MODULES.chat.accent },
              { cmd: 'cargo run -p kerm-meet', color: MODULES.meet.accent },
            ].map((item, idx) => {
              const cIn = interpolate(frame, [252 + idx * 12, 282 + idx * 12], [0, 1], {
                extrapolateLeft: 'clamp',
                extrapolateRight: 'clamp',
                easing: EASE_OUT,
              });
              return (
                <div
                  key={item.cmd}
                  style={{
                    padding: '12px 22px',
                    borderRadius: 10,
                    backgroundColor: '#14141E',
                    border: `1px solid ${item.color}44`,
                    color: UI_COLORS.primary,
                    opacity: cIn,
                    transform: cIn === 1 ? 'none' : `translateY(${interpolate(cIn, [0, 1], [14, 0])}px)`,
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
              opacity: interpolate(frame, [278, 308], [0, 1], {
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
