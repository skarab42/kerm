import React from 'react';
import { AbsoluteFill, Easing, interpolate, spring, useCurrentFrame, useVideoConfig } from 'remotion';
import { FONT_MONO, FONT_SANS, MODULES, TUI_THEMES } from '../brand';
import { DotMatrix } from '../components/DotMatrix';
import { TerminalFrame } from '../components/TerminalFrame';

const EASE_OUT = Easing.bezier(0.22, 1, 0.36, 1);

const VU_CHARS = ['▁', '▂', '▃', '▄', '▅', '▆', '▇'];

function vuMeter(frame: number, seed: number): string {
  return [0, 1, 2, 3]
    .map((i) => {
      const v = Math.abs(Math.sin(frame * 0.2 + seed + i * 1.15));
      return VU_CHARS[Math.min(VU_CHARS.length - 1, Math.floor(v * VU_CHARS.length))];
    })
    .join('');
}

// Rich 16:9 Halfblocks terminal video frame matching real kerm-meet aesthetic
const HalfblockStage: React.FC<{ frame: number }> = ({ frame }) => {
  const cols = 48;
  const rows = 13;
  const sway = Math.sin(frame * 0.06) * 1.1;

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        justifyContent: 'center',
        lineHeight: 1.0,
        fontSize: 15,
        letterSpacing: 0,
        userSelect: 'none',
      }}
    >
      {Array.from({ length: rows }).map((_, r) => (
        <div key={r} style={{ display: 'flex' }}>
          {Array.from({ length: cols }).map((__, c) => {
            const nx = (c - cols / 2 - sway) / (cols / 2);
            const ny = (r - rows / 2) / (rows / 2);

            // Warm sunlit office/studio shelf background
            let topColor = '#283044';
            let botColor = '#232A3C';
            if (c > 32 && r < 9) {
              // Bright window glow on right side
              topColor = '#B9C4D6';
              botColor = '#9AA8BF';
            } else if (c < 14 && r > 2 && r < 10) {
              // Warm bookshelf / lamp accent on left
              topColor = r % 2 === 0 ? '#5D4C3E' : '#3E3947';
              botColor = '#34303F';
            } else if (r < 3) {
              topColor = '#4B4540';
              botColor = '#3E3B3B';
            }

            // Shoulders / dark sweater
            const bodyDist = Math.hypot(nx * 1.45, (ny - 0.92) * 1.1);
            if (bodyDist < 0.72 && ny > 0.12) {
              topColor = '#2A3F6E';
              botColor = '#1E2E52';
            }

            // Head silhouette with warm skin & hair shading
            const headDist = Math.hypot(nx * 2.55, (ny + 0.12) * 1.55);
            if (headDist < 0.56) {
              topColor = ny < -0.35 ? '#3C2F28' : '#C99B7B';
              botColor = ny > 0.08 ? '#3B2D26' : '#B58565';
              // Glasses hint
              if (Math.abs(ny + 0.12) < 0.11 && Math.abs(nx) < 0.16 && Math.abs(nx) > 0.03) {
                topColor = '#252224';
              }
            }

            return (
              <span key={c} style={{ color: topColor, backgroundColor: botColor }}>
                ▀
              </span>
            );
          })}
        </div>
      ))}
    </div>
  );
};

export const MeetScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = TUI_THEMES.charm;

  // Total: 864 frames (overlaps 24 frames with Chat & Outro)
  const cardIn = interpolate(frame, [0, 28], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const cardOut = interpolate(frame, [104, 136], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const cardOpacity = cardIn * (1 - cardOut);
  const cardY = interpolate(cardIn, [0, 1], [20, 0]) + interpolate(cardOut, [0, 1], [0, -26]);

  const termEnter = interpolate(frame, [120, 158], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });

  const sceneExit = interpolate(frame, [830, 862], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const sceneFadeOut = 1 - sceneExit;
  const sceneExitY = interpolate(sceneExit, [0, 1], [0, -22]);

  // Smooth 30-frame cross-dissolve from Lobby -> Live Room (296..326)
  const roomTransition = interpolate(frame, [296, 326], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const showLobbyLayer = frame < 330;
  const showRoomLayer = frame >= 294;
  const isLobby = frame < 312;

  const roomSlug = 'daily-standup';
  const typedSlugLen = Math.floor(
    interpolate(frame, [162, 260], [0, roomSlug.length], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
    }),
  );

  const roomMsg1Pop = spring({
    frame: frame - 420,
    fps,
    config: { damping: 16, stiffness: 150 },
  });
  const roomMsg2Pop = spring({
    frame: frame - 560,
    fps,
    config: { damping: 16, stiffness: 150 },
  });

  const termScale = 1;
  const termY = termEnter === 1 ? 0 : Math.round(interpolate(termEnter, [0, 1], [38, 0]));

  return (
    <AbsoluteFill
      style={{
        justifyContent: 'center',
        alignItems: 'center',
        opacity: sceneFadeOut,
        overflow: 'hidden',
      }}
    >
      <div
        style={{
          position: 'absolute',
          width: 900,
          height: 620,
          borderRadius: 999,
          background: `radial-gradient(circle, ${MODULES.meet.accent}1E 0%, transparent 68%)`,
          filter: 'blur(36px)',
          opacity: cardIn,
        }}
      />

      {/* Beat 1: Morphing Title Card */}
      {frame < 140 && (
        <div
          style={{
            position: 'absolute',
            opacity: cardOpacity,
            transform: cardY === 0 ? 'none' : `translateY(${cardY}px)`,
            display: 'flex',
            alignItems: 'center',
            gap: 40,
            zIndex: 2,
          }}
        >
          <DotMatrix moduleId="meet" size={138} staggerStartFrame={6} audioPulse />
          <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 16 }}>
              <span
                style={{
                  fontFamily: FONT_SANS,
                  fontSize: 68,
                  fontWeight: 700,
                  color: '#F4F4F7',
                  letterSpacing: '-0.04em',
                  lineHeight: 0.95,
                }}
              >
                kerm
              </span>
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 28,
                  fontWeight: 600,
                  color: MODULES.meet.accent,
                  backgroundColor: `${MODULES.meet.accent}20`,
                  border: `1px solid ${MODULES.meet.accent}38`,
                  padding: '6px 14px',
                  borderRadius: 10,
                  lineHeight: 1,
                  marginTop: 14,
                }}
              >
                /meet
              </span>
            </div>
            <div style={{ fontFamily: FONT_SANS, fontSize: 22, color: '#A0A0B8', marginTop: 12, lineHeight: 1.2 }}>
              {MODULES.meet.tagline}
            </div>
            <div
              style={{
                fontFamily: FONT_MONO,
                fontSize: 13,
                color: '#6E6E88',
                marginTop: 10,
                letterSpacing: '0.1em',
                lineHeight: 1.2,
              }}
            >
              {MODULES.meet.code} · WEBRTC · OPUS 48KHZ · VP8 VIDEO
            </div>
          </div>
        </div>
      )}

      {/* Beat 2 & 3: Frameless Lobby -> Faithful Live Conferencing Room */}
      {frame >= 118 && (
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            gap: 22,
            zIndex: 2,
            transform: sceneExitY === 0 ? 'none' : `translateY(${sceneExitY}px)`,
          }}
        >
          <TerminalFrame
            title={isLobby ? 'kerm-meet — lobby' : 'kerm-meet — # daily-standup'}
            bg={t.bg}
            accentGlow={MODULES.meet.accent}
            width={1560}
            height={780}
            scale={termScale}
            translateY={termY}
            opacity={termEnter}
          >
            <div style={{ flex: 1, position: 'relative', display: 'flex', minHeight: 0 }}>
            {showLobbyLayer && (
              /* Frameless Lobby */
              <div
                style={{
                  position: 'absolute',
                  inset: 0,
                  opacity: 1 - roomTransition,
                  transform:
                    roomTransition === 0
                      ? 'none'
                      : `translateY(${Math.round(interpolate(roomTransition, [0, 1], [0, -18]))}px)`,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  color: t.text,
                  fontSize: 16,
                }}
              >
                <div style={{ display: 'flex', gap: 48, width: 920, alignItems: 'flex-start' }}>
                  <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', paddingTop: 14 }}>
                    <DotMatrix moduleId="meet" size={146} audioPulse />
                    <div style={{ color: t.textMuted, fontSize: 14, marginTop: 14 }}>KRM-02</div>
                  </div>
                  <div style={{ flex: 1, display: 'flex', flexDirection: 'column', gap: 14 }}>
                    <div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                        <span
                          style={{
                            backgroundColor: t.accent,
                            color: t.badgeFg,
                            fontWeight: 700,
                            padding: '2px 10px',
                            borderRadius: 2,
                          }}
                        >
                          kerm-meet
                        </span>
                        <span style={{ fontWeight: 700, fontSize: 18 }}>Join or create a room</span>
                      </div>
                      <div style={{ height: 1, backgroundColor: t.divider, marginTop: 10 }} />
                    </div>
                    <div style={{ color: t.textMuted }}>
                      Enter a room name or meeting URL to connect live
                    </div>

                    <div
                      style={{
                        border: `1.5px solid ${t.accent}`,
                        borderRadius: 8,
                        padding: '0 14px',
                        height: 46,
                        display: 'flex',
                        alignItems: 'center',
                        position: 'relative',
                      }}
                    >
                      <span
                        style={{
                          position: 'absolute',
                          top: -11,
                          left: 12,
                          backgroundColor: t.bg,
                          padding: '0 6px',
                          color: t.accent,
                          fontSize: 13,
                          fontWeight: 600,
                        }}
                      >
                        Room slug or URL
                      </span>
                      <span>
                        {roomSlug.slice(0, typedSlugLen)}
                        <span style={{ backgroundColor: t.accentSecondary, color: t.badgeFg }}>
                          {'\u00A0'}
                        </span>
                      </span>
                    </div>

                    <div
                      style={{
                        border: `1px solid ${t.divider}`,
                        borderRadius: 8,
                        padding: '0 14px',
                        height: 46,
                        display: 'flex',
                        alignItems: 'center',
                        position: 'relative',
                        marginTop: 4,
                      }}
                    >
                      <span
                        style={{
                          position: 'absolute',
                          top: -11,
                          left: 12,
                          backgroundColor: t.bg,
                          padding: '0 6px',
                          color: t.textMuted,
                          fontSize: 13,
                        }}
                      >
                        Display name
                      </span>
                      <span>Sebastien</span>
                    </div>

                    <div style={{ marginTop: 6 }}>
                      <div style={{ color: t.textMuted, fontSize: 13, fontWeight: 700 }}>
                        RECENT ROOMS
                      </div>
                      <div style={{ marginTop: 4, paddingLeft: 14 }}>daily-standup</div>
                      <div style={{ paddingLeft: 14, color: t.textMuted }}>rust-tui-review</div>
                    </div>
                  </div>
                </div>
              </div>
            )}
            {showRoomLayer && (
              /* Faithful Live Room matching real screenshot */
              <div
                style={{
                  position: 'absolute',
                  inset: 0,
                  opacity: roomTransition,
                  display: 'flex',
                  flexDirection: 'column',
                  minHeight: 0,
                  color: t.text,
                }}
              >
                {/* Unified Top Bar */}
                <div style={{ display: 'flex', fontSize: 15, flexShrink: 0 }}>
                  <div
                    style={{
                      width: 280,
                      padding: '9px 14px',
                      borderRight: `1px solid ${t.divider}`,
                      borderBottom: `2px solid ${t.accent}`,
                      display: 'flex',
                      alignItems: 'center',
                      gap: 10,
                      flexShrink: 0,
                    }}
                  >
                    <span
                      style={{
                        backgroundColor: t.accent,
                        color: t.badgeFg,
                        fontWeight: 700,
                        padding: '1px 8px',
                        borderRadius: 2,
                        fontSize: 14,
                      }}
                    >
                      kerm-meet
                    </span>
                    <span style={{ color: t.text, fontWeight: 700, fontSize: 14 }}>daily-standup</span>
                  </div>

                  <div
                    style={{
                      flex: 1,
                      padding: '9px 20px',
                      borderBottom: `1px solid ${t.divider}`,
                      display: 'flex',
                      alignItems: 'center',
                      gap: 18,
                    }}
                  >
                    <span style={{ fontWeight: 700 }}># daily-standup</span>
                    <span style={{ color: t.textMuted, fontSize: 14 }}>Audio: live (Opus · TURN)</span>
                  </div>
                </div>

                {/* Main Split: Participants Sidebar + Video/Chat Workspace */}
                <div style={{ flex: 1, display: 'flex', minHeight: 0, fontSize: 15, lineHeight: 1.5 }}>
                  {/* Participants Sidebar */}
                  <div
                    style={{
                      width: 280,
                      padding: '16px 14px',
                      borderRight: `1px solid ${t.divider}`,
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 8,
                      flexShrink: 0,
                    }}
                  >
                    <div style={{ color: t.textMuted, fontSize: 13, fontWeight: 700, marginBottom: 4 }}>
                      ▾ PARTICIPANTS (3)
                    </div>

                    <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                      <span>
                        <span style={{ color: t.statusOnline }}>● </span>
                        <span style={{ color: t.accentSecondary }}>alice</span>
                      </span>
                      <span style={{ display: 'flex', gap: 8 }}>
                        <span style={{ color: MODULES.meet.accent }}>{vuMeter(frame, 1.2)}</span>
                        <span style={{ color: t.accentSecondary }}>[V] [mod]</span>
                      </span>
                    </div>

                    <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                      <span>
                        <span style={{ color: t.textMuted }}>○ </span>
                        <span style={{ color: t.accentSecondary }}>Sebastien (you)</span>
                      </span>
                      <span style={{ color: t.accentSecondary }}>[mod]</span>
                    </div>

                    <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                      <span>
                        <span style={{ color: t.statusOnline }}>● </span>
                        <span style={{ color: t.text }}>bob</span>
                      </span>
                      <span style={{ color: t.textMuted }}>{vuMeter(frame, 4.1).slice(0, 2)}</span>
                    </div>
                  </div>

                  {/* Right Workspace: Video Stage + Room Chat + Composer */}
                  <div style={{ flex: 1, display: 'flex', flexDirection: 'column', minWidth: 0 }}>
                    {/* Video Stage */}
                    <div
                      style={{
                        padding: '10px 20px 14px 20px',
                        borderBottom: `1px solid ${t.divider}`,
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 8,
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 14 }}>
                        <span>
                          <span style={{ color: t.statusOnline }}>● </span>
                          <span style={{ color: t.accentSecondary, fontWeight: 700 }}>alice [Auto]</span>
                        </span>
                        <span style={{ color: t.textMuted }}>320×180 · Halfblocks</span>
                      </div>
                      <HalfblockStage frame={frame} />
                    </div>

                    {/* Room Chat Stream */}
                    <div
                      style={{
                        flex: 1,
                        padding: '14px 20px',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 10,
                        overflow: 'hidden',
                      }}
                    >
                      {frame < 420 && (
                        <div style={{ color: t.textMuted, fontSize: 14 }}>
                          No messages yet — press Tab to chat, or /? for help
                        </div>
                      )}
                      {frame >= 420 && (
                        <div
                          style={{
                            borderLeft: `3px solid ${t.nicks[0]}`,
                            paddingLeft: 10,
                            opacity: roomMsg1Pop,
                            transform: `translateY(${interpolate(roomMsg1Pop, [0, 1], [10, 0])}px)`,
                          }}
                        >
                          <span style={{ color: t.nicks[0], fontWeight: 700 }}>alice</span>
                          <span style={{ color: t.textMuted, fontSize: 13, marginLeft: 8 }}>14:15</span>
                          <div>Audio is crystal clear from the terminal!</div>
                        </div>
                      )}
                      {frame >= 560 && (
                        <div
                          style={{
                            borderLeft: `3px solid ${t.nicks[2]}`,
                            paddingLeft: 10,
                            opacity: roomMsg2Pop,
                            transform: `translateY(${interpolate(roomMsg2Pop, [0, 1], [10, 0])}px)`,
                          }}
                        >
                          <span style={{ color: t.nicks[2], fontWeight: 700 }}>bob</span>
                          <span style={{ color: t.textMuted, fontSize: 13, marginLeft: 8 }}>14:16</span>
                          <div>Pure-Rust Opus + VP8 inside a TUI is wild 🔥</div>
                        </div>
                      )}
                    </div>

                    {/* Room Composer with > prompt + block cursor */}
                    <div
                      style={{
                        borderTop: `1px solid ${t.divider}`,
                        padding: '10px 20px 12px 20px',
                        color: t.textMuted,
                        fontSize: 15,
                      }}
                    >
                      <span style={{ color: t.text, marginRight: 6 }}>&gt;</span>
                      <span style={{ backgroundColor: t.textMuted, color: t.bg }}>M</span>
                      essage room or /audio, /video, /theme, /help, /leave...
                    </div>
                  </div>
                </div>

                {/* Status strip matching real screenshot */}
                <div
                  style={{
                    borderTop: `1px solid ${t.divider}`,
                    padding: '6px 16px',
                    fontSize: 13,
                    color: t.textMuted,
                  }}
                >
                  <span style={{ color: t.statusOnline }}>●</span>{' '}
                  <strong style={{ color: t.text }}># daily-standup</strong> • Mic muted • Cam off
                </div>
              </div>
            )}
            </div>

            {/* Real bracketless help bar */}
            <div
              style={{
                borderTop: isLobby ? `1px solid ${t.divider}` : 'none',
                padding: '4px 16px 10px 16px',
                fontSize: 13,
                color: t.textMuted,
                display: 'flex',
                justifyContent: 'space-between',
              }}
            >
              <div style={{ display: 'flex', gap: 16 }}>
                {(isLobby
                  ? [
                      ['↵', 'Join'],
                      ['Tab', 'Next'],
                      ['Ctrl+N', 'Random'],
                      ['Ctrl+T', 'Theme'],
                      ['Ctrl+C', 'Quit'],
                    ]
                  : [
                      ['m', 'Mic'],
                      ['v', 'Cam'],
                      ['h', 'Hand'],
                      ['w', 'Video'],
                      ['a', 'Audio'],
                      ['Tab', 'Chat'],
                      ['l', 'Leave'],
                      ['?', 'Help'],
                      ['Ctrl+C', 'Quit'],
                    ]
                ).map(([k, v]) => (
                  <span key={k}>
                    <span style={{ color: t.accentSecondary, fontWeight: 700 }}>{k}</span> {v}
                  </span>
                ))}
              </div>
              <span style={{ color: MODULES.meet.accent }}>KRM-02</span>
            </div>
          </TerminalFrame>

          <div style={{ display: 'flex', gap: 14, fontFamily: FONT_MONO, fontSize: 14, color: '#A6A6BE' }}>
            {['Pure-Rust WebRTC', 'Opus 48kHz Audio', 'VP8 Halfblocks Video', 'Zero Browser Needed'].map(
              (label, idx) => {
                const pIn = interpolate(frame, [142 + idx * 7, 168 + idx * 7], [0, 1], {
                  extrapolateLeft: 'clamp',
                  extrapolateRight: 'clamp',
                  easing: EASE_OUT,
                });
                return (
                  <span
                    key={label}
                    style={{
                      padding: '6px 14px',
                      borderRadius: 99,
                      backgroundColor: 'rgba(255,255,255,0.04)',
                      border: `1px solid ${MODULES.meet.accent}33`,
                      opacity: pIn,
                      transform: pIn === 1 ? 'none' : `translateY(${Math.round(interpolate(pIn, [0, 1], [10, 0]))}px)`,
                    }}
                  >
                    <span style={{ color: MODULES.meet.accent }}>●</span> {label}
                  </span>
                );
              },
            )}
          </div>
        </div>
      )}
    </AbsoluteFill>
  );
};
