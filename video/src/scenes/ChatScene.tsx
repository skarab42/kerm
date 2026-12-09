import React from 'react';
import { AbsoluteFill, Easing, interpolate, spring, useCurrentFrame, useVideoConfig } from 'remotion';
import { FONT_MONO, FONT_SANS, MODULES, TUI_THEMES, TuiThemeName } from '../brand';
import { DotMatrix } from '../components/DotMatrix';
import { TerminalFrame } from '../components/TerminalFrame';

const EASE_OUT = Easing.bezier(0.22, 1, 0.36, 1);

// Compact 16:9 Halfblocks preview inside the in-TUI media preview modal
const MiniHalfblockPreview: React.FC<{ accent: string; accent2: string }> = ({
  accent,
  accent2,
}) => {
  const cols = 34;
  const rows = 9;
  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        lineHeight: 1.0,
        fontSize: 13,
        letterSpacing: 0,
      }}
    >
      {Array.from({ length: rows }).map((_, r) => (
        <div key={r} style={{ display: 'flex' }}>
          {Array.from({ length: cols }).map((__, c) => {
            const isHeader = r === 0;
            const isSidebar = c < 7 && r > 0;
            const isWave =
              r >= 3 &&
              r <= 6 &&
              c >= 12 &&
              c <= 28 &&
              Math.abs(Math.sin(c * 0.45) * 1.4 + 4.5 - r) < 1.0;
            const isBox = r >= 7 && c >= 10 && c <= 30;
            let top = '#151822';
            let bot = '#12151E';
            if (isHeader) {
              top = c < 6 ? accent : '#222638';
              bot = '#191C2B';
            } else if (isSidebar) {
              top = r % 2 === 0 ? '#23283A' : '#181C2A';
              bot = '#161A26';
            } else if (isWave) {
              top = accent2;
              bot = accent;
            } else if (isBox) {
              top = '#272C40';
              bot = '#1D2132';
            }
            return (
              <span key={c} style={{ color: top, backgroundColor: bot }}>
                ▀
              </span>
            );
          })}
        </div>
      ))}
    </div>
  );
};

export const ChatScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  // Total: 924 frames (overlaps 24 frames with Intro & Meet)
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

  const sceneExit = interpolate(frame, [890, 922], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const sceneFadeOut = 1 - sceneExit;
  const sceneExitY = interpolate(sceneExit, [0, 1], [0, -22]);

  let themeName: TuiThemeName = 'charm';
  const showThemeModal = frame >= 700 && frame < 886;
  let themeModalIdx = 0;
  if (showThemeModal) {
    if (frame < 764) {
      themeName = 'tokyo';
      themeModalIdx = 1;
    } else if (frame < 826) {
      themeName = 'laurent';
      themeModalIdx = 2;
    } else {
      themeName = 'charm';
      themeModalIdx = 0;
    }
  }
  const themeModalIn = interpolate(frame, [700, 720], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const themeModalOut = interpolate(frame, [866, 886], [1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const themeModalAlpha = themeModalIn * themeModalOut;
  const t = TUI_THEMES[themeName];

  const isTyping = frame >= 165 && frame < 240;
  const showNewMsg = frame >= 240;
  const newMsgProgress = spring({
    frame: frame - 240,
    fps,
    config: { damping: 16, stiffness: 150 },
  });

  const showReaction = frame >= 278;
  const reactionPop = spring({
    frame: frame - 278,
    fps,
    config: { damping: 12, stiffness: 210 },
  });

  const rawThread = spring({
    frame: frame - 315,
    fps,
    config: { damping: 20, stiffness: 130 },
  });
  const threadOpen = rawThread > 0.995 ? 1 : rawThread;
  const threadWidth = Math.round(interpolate(threadOpen, [0, 1], [0, 440]));

  const draftText = 'Ship it! Merging PR #42 now';
  const typedChars =
    frame >= 375 && frame < 465
      ? Math.floor(
          interpolate(frame, [375, 452], [0, draftText.length], { extrapolateRight: 'clamp' }),
        )
      : 0;
  const showThreadReply = frame >= 465;
  const threadReplyPop = spring({
    frame: frame - 465,
    fps,
    config: { damping: 15, stiffness: 160 },
  });

  const showMediaPreview = frame >= 560 && frame < 692;
  const mediaIn = interpolate(frame, [560, 582], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const mediaOut = interpolate(frame, [670, 692], [1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE_OUT,
  });
  const mediaAlpha = mediaIn * mediaOut;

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
          background: `radial-gradient(circle, ${MODULES.chat.accent}1E 0%, transparent 68%)`,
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
          <DotMatrix moduleId="chat" size={138} staggerStartFrame={6} />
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
                  color: MODULES.chat.accent,
                  backgroundColor: `${MODULES.chat.accent}20`,
                  border: `1px solid ${MODULES.chat.accent}38`,
                  padding: '6px 14px',
                  borderRadius: 10,
                  lineHeight: 1,
                  marginTop: 14,
                }}
              >
                /chat
              </span>
            </div>
            <div style={{ fontFamily: FONT_SANS, fontSize: 22, color: '#A0A0B8', marginTop: 12, lineHeight: 1.2 }}>
              {MODULES.chat.tagline}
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
              {MODULES.chat.code} · PUSHER REAL-TIME · THREADS · MEDIA PREVIEW
            </div>
          </div>
        </div>
      )}

      {/* Beat 2..5: Faithful kerm-chat TUI matching real screenshot */}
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
            title="kerm-chat — ksuite-dev / #general"
            bg={t.bg}
            accentGlow={MODULES.chat.accent}
            width={1560}
            height={780}
            scale={termScale}
            translateY={termY}
            opacity={termEnter}
          >
            {/* Unified Top Header Bar (aligned across sidebar, messages, thread) */}
            <div
              style={{
                display: 'flex',
                borderBottom: `1px solid ${t.divider}`,
                fontSize: 15,
                flexShrink: 0,
              }}
            >
              {/* Sidebar header */}
              <div
                style={{
                  width: 276,
                  padding: '9px 14px',
                  borderRight: `1px solid ${t.divider}`,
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
                  kerm-chat
                </span>
                <span style={{ color: t.text, fontWeight: 700, fontSize: 14 }}>ksuite-dev</span>
              </div>

              {/* Channel header */}
              <div
                style={{
                  flex: 1,
                  padding: '9px 20px',
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  minWidth: 0,
                }}
              >
                <div>
                  <span style={{ color: t.accent, fontWeight: 700 }}># general</span>
                  <span style={{ color: t.textMuted, marginLeft: 14, fontSize: 14 }}>
                    kerm suite · Rust TUI engineering
                  </span>
                </div>
                <span style={{ color: t.accentSecondary, fontSize: 13 }}>↑ 12l · [End]</span>
              </div>

              {/* Thread header */}
              {threadWidth > 4 && (
                <div
                  style={{
                    width: threadWidth,
                    borderLeft: `1px solid ${t.divider}`,
                    padding: '9px 18px',
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    whiteSpace: 'nowrap',
                    overflow: 'hidden',
                    flexShrink: 0,
                  }}
                >
                  <span style={{ color: t.text, fontWeight: 700 }}>
                    Thread · {showThreadReply ? '2 replies' : '1 reply'}
                  </span>
                  <span style={{ color: t.textMuted, fontSize: 13 }}>[Esc] Close</span>
                </div>
              )}
            </div>

            {/* Body columns */}
            <div style={{ flex: 1, display: 'flex', minHeight: 0, fontSize: 15, lineHeight: 1.5, color: t.text }}>
              {/* Sidebar */}
              <div
                style={{
                  width: 276,
                  padding: '14px 14px',
                  borderRight: `1px solid ${t.divider}`,
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 16,
                  flexShrink: 0,
                }}
              >
                <div>
                  <div style={{ color: t.textMuted, fontSize: 13, fontWeight: 700, marginBottom: 4 }}>
                    ▾ CHANNELS
                  </div>
                  <div style={{ color: t.accent, fontWeight: 700, padding: '2px 0' }}>
                    ▎ # general
                  </div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', padding: '2px 0' }}>
                    <span>  # dev</span>
                    <span style={{ color: t.badgeUnread, fontWeight: 700 }}>3</span>
                  </div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', padding: '2px 0' }}>
                    <span>  # ops</span>
                    <span style={{ color: t.badgeMention, fontWeight: 700 }}>@1</span>
                  </div>
                  <div style={{ padding: '2px 0', color: t.textMuted }}>  # random</div>
                </div>

                <div>
                  <div style={{ color: t.textMuted, fontSize: 13, fontWeight: 700, marginBottom: 4 }}>
                    ▾ DIRECT MESSAGES
                  </div>
                  <div style={{ padding: '2px 0' }}>
                    <span style={{ color: t.statusOnline }}>● </span>alice
                  </div>
                  <div style={{ padding: '2px 0' }}>
                    <span style={{ color: t.statusOnline }}>● </span>bob
                  </div>
                  <div style={{ padding: '2px 0', color: t.textMuted }}>
                    <span style={{ color: t.statusAway }}>◐ </span>charlie
                  </div>
                </div>
              </div>

              {/* Main Messages Column */}
              <div style={{ flex: 1, display: 'flex', flexDirection: 'column', minWidth: 0 }}>
                <div
                  style={{
                    flex: 1,
                    padding: '14px 22px 8px 22px',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 14,
                    overflow: 'hidden',
                  }}
                >
                  <div style={{ textAlign: 'center', color: t.textMuted, fontSize: 13 }}>
                    ────────── 2026-12-09 ──────────
                  </div>

                  {/* Message 1: alice (continuous left gutter bar ▎) */}
                  <div style={{ borderLeft: `3px solid ${t.nicks[0]}`, paddingLeft: 10 }}>
                    <div>
                      <span style={{ color: t.nicks[0], fontWeight: 700 }}>alice</span>
                      <span style={{ color: t.textMuted, fontSize: 13, marginLeft: 10 }}>14:10</span>
                    </div>
                    <div>
                      Ready to ship the new <strong style={{ color: t.accent }}>7×7 dot-matrix</strong> brand kit?
                    </div>
                    <div style={{ color: t.accentSecondary, fontSize: 14 }}>
                      [image: kerm-brand-kit.png] <span style={{ color: t.textMuted }}>— 80 KB</span>
                    </div>
                  </div>

                  {/* Message 2: bob (selected with thicker bar when thread opens) */}
                  <div
                    style={{
                      borderLeft: `3px solid ${threadOpen > 0.2 ? t.accent : t.nicks[1]}`,
                      paddingLeft: 10,
                      backgroundColor: threadOpen > 0.2 ? `${t.selectionBg}77` : 'transparent',
                      paddingTop: 2,
                      paddingBottom: 2,
                      borderRadius: '0 4px 4px 0',
                    }}
                  >
                    <div>
                      <span style={{ color: t.nicks[1], fontWeight: 700 }}>bob</span>
                      <span style={{ color: t.textMuted, fontSize: 13, marginLeft: 10 }}>14:11</span>
                    </div>
                    <div>
                      100%!{' '}
                      <span
                        style={{
                          backgroundColor: 'rgba(255,255,255,0.08)',
                          color: t.accentSecondary,
                          padding: '1px 6px',
                          borderRadius: 4,
                          fontSize: 14,
                        }}
                      >
                        cargo test --workspace
                      </span>{' '}
                      is completely green.
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 12, marginTop: 3 }}>
                      {showReaction && (
                        <span
                          style={{
                            display: 'inline-block',
                            transform: `scale(${reactionPop})`,
                            backgroundColor: `${t.accent}28`,
                            color: t.text,
                            fontSize: 13,
                            padding: '0 7px',
                            borderRadius: 4,
                          }}
                        >
                          🚀 2
                        </span>
                      )}
                      <span style={{ color: t.accentSecondary, fontSize: 13 }}>
                        ↳ {showThreadReply ? '2' : '1'} rep
                      </span>
                    </div>
                  </div>

                  {/* Message 3: live incoming Pusher message */}
                  {showNewMsg && (
                    <div
                      style={{
                        borderLeft: `3px solid ${t.nicks[2]}`,
                        paddingLeft: 10,
                        opacity: newMsgProgress,
                        transform: `translateY(${interpolate(newMsgProgress, [0, 1], [14, 0])}px)`,
                      }}
                    >
                      <div>
                        <span style={{ color: t.nicks[2], fontWeight: 700 }}>charlie</span>
                        <span style={{ color: t.textMuted, fontSize: 13, marginLeft: 10 }}>14:12</span>
                      </div>
                      <div>
                        Frameless onboarding + <span style={{ color: t.accent }}>KRM-01</span> looks super clean ✨
                      </div>
                    </div>
                  )}
                </div>

                {/* Fixed 1-line transient typing slot */}
                <div style={{ height: 22, padding: '0 22px', color: t.textMuted, fontSize: 13, fontStyle: 'italic' }}>
                  {isTyping ? 'charlie is typing...' : ''}
                </div>

                {/* Open Charm Composer with > prompt */}
                <div
                  style={{
                    borderTop: `1px solid ${t.divider}`,
                    padding: '10px 22px 12px 22px',
                    color: t.textMuted,
                    fontSize: 15,
                  }}
                >
                  <span style={{ color: t.textMuted, marginRight: 8 }}>&gt;</span>Message #general...
                </div>
              </div>

              {/* Adaptive Thread Split Panel */}
              {threadWidth > 4 && (
                <div
                  style={{
                    width: threadWidth,
                    borderLeft: `1px solid ${t.divider}`,
                    display: 'flex',
                    flexDirection: 'column',
                    overflow: 'hidden',
                    flexShrink: 0,
                  }}
                >
                  <div
                    style={{
                      flex: 1,
                      padding: '14px 18px',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 12,
                    }}
                  >
                    {/* Root post */}
                    <div style={{ borderLeft: `3px solid ${t.nicks[1]}`, paddingLeft: 10 }}>
                      <div style={{ fontSize: 14 }}>
                        <span style={{ color: t.nicks[1], fontWeight: 700 }}>bob</span>
                        <span style={{ color: t.textMuted, marginLeft: 8, fontSize: 12 }}>14:11</span>
                      </div>
                      <div style={{ fontSize: 14 }}>cargo test --workspace is completely green.</div>
                    </div>

                    <div style={{ textAlign: 'center', color: t.textMuted, fontSize: 12 }}>
                      ────── {showThreadReply ? '2 replies' : '1 reply'} ──────
                    </div>

                    {/* Reply 1 */}
                    <div style={{ borderLeft: `3px solid ${t.nicks[0]}`, paddingLeft: 10 }}>
                      <div style={{ fontSize: 14 }}>
                        <span style={{ color: t.nicks[0], fontWeight: 700 }}>alice</span>
                        <span style={{ color: t.textMuted, marginLeft: 8, fontSize: 12 }}>14:12</span>
                      </div>
                      <div style={{ fontSize: 14 }}>Zero clippy warnings too?</div>
                    </div>

                    {/* Reply 2 (typed live) */}
                    {showThreadReply && (
                      <div
                        style={{
                          borderLeft: `3px solid ${t.nicks[2]}`,
                          paddingLeft: 10,
                          opacity: threadReplyPop,
                          transform: `translateY(${interpolate(threadReplyPop, [0, 1], [10, 0])}px)`,
                        }}
                      >
                        <div style={{ fontSize: 14 }}>
                          <span style={{ color: t.nicks[2], fontWeight: 700 }}>you</span>
                          <span style={{ color: t.textMuted, marginLeft: 8, fontSize: 12 }}>14:12</span>
                        </div>
                        <div style={{ fontSize: 14 }}>{draftText}</div>
                      </div>
                    )}
                  </div>

                  {/* Thread composer with > prompt */}
                  <div
                    style={{
                      borderTop: `1px solid ${t.divider}`,
                      padding: '10px 18px 12px 18px',
                      fontSize: 14,
                      color: typedChars > 0 ? t.text : t.textMuted,
                      whiteSpace: 'nowrap',
                    }}
                  >
                    <span style={{ color: t.accent, marginRight: 8 }}>&gt;</span>
                    {typedChars > 0 ? (
                      <>
                        {draftText.slice(0, typedChars)}
                        <span style={{ backgroundColor: t.accent, color: t.badgeFg }}> </span>
                      </>
                    ) : (
                      'Reply in thread...'
                    )}
                  </div>
                </div>
              )}
            </div>

            {/* Footer status strip + real bracketless help bar */}
            <div
              style={{
                borderTop: `1px solid ${t.divider}`,
                padding: '6px 16px',
                display: 'flex',
                justifyContent: 'space-between',
                fontSize: 13,
                color: t.textMuted,
              }}
            >
              <div>
                <span style={{ color: t.statusOnline }}>●</span>{' '}
                <strong style={{ color: t.text }}>ksuite-dev / #general</strong> • 57 msgs •{' '}
                <span style={{ color: t.statusOnline }}>●</span> you
              </div>
              <div>theme: {themeName}</div>
            </div>
            <div
              style={{
                padding: '3px 16px 10px 16px',
                fontSize: 13,
                color: t.textMuted,
                display: 'flex',
                gap: 16,
              }}
            >
              {[
                ['t', 'Thread'],
                ['e', 'Edit'],
                ['d', 'Delete'],
                ['r', 'React'],
                ['v', 'Preview'],
                ['Ctrl+K', 'Jump'],
                ['Tab', 'Focus'],
                ['Ctrl+C', 'Quit'],
                ['/?', 'Help'],
              ].map(([k, v]) => (
                <span key={k}>
                  <span style={{ color: t.accentSecondary, fontWeight: 700 }}>{k}</span> {v}
                </span>
              ))}
            </div>

            {/* In-TUI Media Preview Modal (matches real screenshot!) */}
            {showMediaPreview && (
              <>
                <div
                  style={{
                    position: 'absolute',
                    inset: 0,
                    backgroundColor: `rgba(6, 6, 12, ${0.34 * mediaAlpha})`,
                  }}
                />
                <div
                  style={{
                    position: 'absolute',
                    top: '50%',
                    left: '44%',
                    transform: `translate(-50%, calc(-50% + ${Math.round(interpolate(mediaIn, [0, 1], [16, 0]))}px))`,
                    opacity: mediaAlpha,
                    width: 440,
                    backgroundColor: t.bg,
                    border: `1.5px solid ${t.accent}`,
                    borderRadius: 10,
                    padding: '14px 18px',
                    boxShadow: '0 24px 64px rgba(0,0,0,0.78)',
                  }}
                >
                  <div
                    style={{
                      position: 'absolute',
                      top: -11,
                      left: 14,
                      backgroundColor: t.bg,
                      padding: '0 8px',
                      color: t.accent,
                      fontSize: 13,
                      fontWeight: 700,
                    }}
                  >
                    kerm-brand-kit.png
                  </div>
                  <div style={{ padding: '8px 0 12px 0' }}>
                    <MiniHalfblockPreview accent={t.accent} accent2={t.accentSecondary} />
                  </div>
                  <div style={{ fontSize: 12, color: t.textMuted }}>1920×1080 · 80 KB</div>
                  <div style={{ fontSize: 13, color: t.textMuted, marginTop: 6, display: 'flex', gap: 14 }}>
                    <span>
                      <span style={{ color: t.accentSecondary, fontWeight: 700 }}>[o]</span> Open
                    </span>
                    <span>
                      <span style={{ color: t.accentSecondary, fontWeight: 700 }}>[s]</span> Save
                    </span>
                    <span>
                      <span style={{ color: t.accentSecondary, fontWeight: 700 }}>[Esc]</span> Close
                    </span>
                  </div>
                </div>
              </>
            )}

            {/* Live /theme picker modal overlay (exact match to real kerm-tui theme picker) */}
            {showThemeModal && (
              <>
                <div
                  style={{
                    position: 'absolute',
                    inset: 0,
                    backgroundColor: `rgba(6, 6, 12, ${0.32 * themeModalAlpha})`,
                  }}
                />
                <div
                  style={{
                    position: 'absolute',
                    top: '50%',
                    left: '50%',
                    transform: `translate(-50%, calc(-50% + ${Math.round(interpolate(themeModalIn, [0, 1], [14, 0]))}px))`,
                    opacity: themeModalAlpha,
                    width: 430,
                    backgroundColor: t.bg,
                    border: `1.5px solid ${t.accent}`,
                    borderRadius: 10,
                    padding: '20px 22px 14px 22px',
                    boxShadow: '0 24px 60px rgba(0,0,0,0.76)',
                    fontSize: 15,
                  }}
                >
                  <div
                    style={{
                      position: 'absolute',
                      top: -11,
                      left: 14,
                      backgroundColor: t.bg,
                      padding: '0 8px',
                      color: t.accent,
                      fontSize: 14,
                      fontWeight: 700,
                    }}
                  >
                    Theme
                  </div>
                  {(
                    [
                      ['charm', ['rgb(177,156,255)', 'rgb(102,217,239)', 'rgb(116,224,179)', 'rgb(255,121,168)']],
                      ['tokyo', ['rgb(122,162,247)', 'rgb(125,207,255)', 'rgb(158,206,106)', 'rgb(247,118,142)']],
                      ['laurent', ['rgb(235,224,198)', 'rgb(204,186,152)', 'rgb(164,184,112)', 'rgb(196,72,82)']],
                      ['light', ['rgb(108,72,204)', 'rgb(0,118,152)', 'rgb(40,152,102)', 'rgb(212,68,116)']],
                    ] as const
                  ).map(([name, swatches], i) => {
                    const active = i === themeModalIdx;
                    return (
                      <div
                        key={name}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          gap: 14,
                          padding: '2px 0',
                        }}
                      >
                        <span
                          style={{
                            width: 112,
                            padding: '1px 8px',
                            borderRadius: 3,
                            backgroundColor: active ? t.selectionBg : 'transparent',
                            color: active ? t.selectionFg : t.text,
                            fontWeight: active ? 700 : 400,
                          }}
                        >
                          {active ? '▸ ' : '  '}
                          {name}
                        </span>
                        <span style={{ display: 'flex', gap: 7, fontSize: 14 }}>
                          {swatches.map((c) => (
                            <span key={c} style={{ color: c }}>
                              ●
                            </span>
                          ))}
                        </span>
                        {name === 'charm' && (
                          <span style={{ color: t.textMuted, fontSize: 14 }}>(current)</span>
                        )}
                      </div>
                    );
                  })}
                  <div
                    style={{
                      marginTop: 18,
                      fontSize: 13,
                      color: t.textMuted,
                      display: 'flex',
                      gap: 14,
                      justifyContent: 'center',
                    }}
                  >
                    <span>
                      <span style={{ color: t.accentSecondary, fontWeight: 700 }}>[Tab/↑↓]</span> Preview
                    </span>
                    <span>
                      <span style={{ color: t.accentSecondary, fontWeight: 700 }}>[↵]</span> Apply
                    </span>
                    <span>
                      <span style={{ color: t.accentSecondary, fontWeight: 700 }}>[Esc]</span> Cancel
                    </span>
                  </div>
                </div>
              </>
            )}
          </TerminalFrame>

          <div style={{ display: 'flex', gap: 14, fontFamily: FONT_MONO, fontSize: 14, color: '#A6A6BE' }}>
            {['Real-time Pusher v7', 'Adaptive Threads', 'In-TUI Media Preview', '4 Built-in Themes'].map(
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
                      border: `1px solid ${MODULES.chat.accent}33`,
                      opacity: pIn,
                      transform: pIn === 1 ? 'none' : `translateY(${Math.round(interpolate(pIn, [0, 1], [10, 0]))}px)`,
                    }}
                  >
                    <span style={{ color: MODULES.chat.accent }}>●</span> {label}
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
