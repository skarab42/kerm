import React from 'react';
import { AbsoluteFill, interpolate, spring, useCurrentFrame, useVideoConfig } from 'remotion';
import { MODULES, RADIUS, TUI_THEMES } from '../brand';
import { DotMatrix } from '../components/DotMatrix';
import { HardwareIndexRail } from '../components/HardwareIndexRail';
import { TerminalFrame } from '../components/TerminalFrame';
import {
  EASE_OUT,
  MEET_DURATION,
  STAGE_HEIGHT,
  STAGE_LEFT,
  STAGE_TOP,
  STAGE_WIDTH,
  computeStageEnvelope,
} from '../timeline';

const VU_CHARS = ['▁', '▂', '▃', '▄', '▅', '▆', '▇'];

const MEET_BEATS = [
  { num: '01', label: 'Pure-Rust WebRTC', start: 0, end: 186 },
  { num: '02', label: 'Opus 48kHz Audio', start: 186, end: 372 },
  { num: '03', label: 'VP8 Halfblocks Video', start: 372, end: 558 },
  { num: '04', label: 'Zero Browser Needed', start: 558, end: MEET_DURATION },
] as const;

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
  const accent = MODULES.meet.accent;

  // Crisp hardware unfold matching ChatScene, zero dead-air intro card
  const { stageOpacity, stageScale, totalClipPct, railOpacity } = computeStageEnvelope(
    frame,
    MEET_DURATION,
  );

  // Smooth 30-frame cross-dissolve from Lobby -> Live Room (176..206)
  const roomTransition = interpolate(frame, [176, 206], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const showLobbyLayer = frame < 210;
  const showRoomLayer = frame >= 174;
  const isLobby = frame < 192;

  const roomSlug = 'daily-standup';
  const typedSlugLen = Math.floor(
    interpolate(frame, [42, 140], [0, roomSlug.length], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
    }),
  );

  const roomMsg1Pop = spring({
    frame: frame - 300,
    fps,
    config: { damping: 16, stiffness: 150 },
  });
  const roomMsg2Pop = spring({
    frame: frame - 440,
    fps,
    config: { damping: 16, stiffness: 150 },
  });

  return (
    <AbsoluteFill style={{ overflow: 'hidden' }}>
      {/* Lobby -> Live Conferencing Room aligned to exact 1480x760 stage */}
      <div
        style={{
          position: 'absolute',
          left: STAGE_LEFT,
          top: STAGE_TOP,
          width: STAGE_WIDTH,
          height: STAGE_HEIGHT,
          opacity: stageOpacity,
          transform: stageScale === 1 ? 'none' : `scale(${stageScale})`,
          clipPath:
            totalClipPct === 0 ? 'none' : `inset(${totalClipPct}% 0 0 0 round ${RADIUS.window}px)`,
        }}
      >
        <TerminalFrame
          title={isLobby ? 'kerm-meet — lobby' : 'kerm-meet — # daily-standup'}
          bg={t.bg}
          width={STAGE_WIDTH}
          height={STAGE_HEIGHT}
        >
          <div style={{ flex: 1, position: 'relative', display: 'flex', minHeight: 0 }}>
            {showLobbyLayer && (
              /* Lobby */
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
                        borderRadius: RADIUS.badge,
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
                        borderRadius: RADIUS.badge,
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
                        <span style={{ color: accent }}>{vuMeter(frame, 1.2)}</span>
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
                      {frame < 300 && (
                        <div style={{ color: t.textMuted, fontSize: 14 }}>
                          No messages yet — press Tab to chat, or /? for help
                        </div>
                      )}
                      {frame >= 300 && (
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
                      {frame >= 440 && (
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
            <span style={{ color: accent }}>KRM-02</span>
          </div>
        </TerminalFrame>
      </div>

      {/* Matching minimal hardware index rail aligned to 1480px */}
      <HardwareIndexRail
        beats={MEET_BEATS}
        accent={accent}
        accentRgb="52, 211, 153"
        opacity={railOpacity}
      />
    </AbsoluteFill>
  );
};
