import React from 'react';
import { FONT_MONO } from '../brand';

interface TerminalFrameProps {
  title: string;
  bg: string;
  accentGlow: string;
  width?: number;
  height?: number;
  scale?: number;
  translateY?: number;
  opacity?: number;
  children: React.ReactNode;
}

export const TerminalFrame: React.FC<TerminalFrameProps> = ({
  title,
  bg,
  accentGlow,
  width = 1480,
  height = 760,
  scale = 1,
  translateY = 0,
  opacity = 1,
  children,
}) => {
  return (
    <div
      style={{
        position: 'relative',
        width,
        height,
        transform:
          scale === 1 && translateY === 0
            ? 'none'
            : `translateY(${translateY}px) scale(${scale})`,
        opacity,
        borderRadius: 18,
        backgroundColor: bg,
        border: '1px solid rgba(255,255,255,0.11)',
        boxShadow: `0 36px 90px rgba(0,0,0,0.68), 0 0 110px ${accentGlow}24`,
        overflow: 'hidden',
        display: 'flex',
        flexDirection: 'column',
        fontFamily: FONT_MONO,
      }}
    >
      {/* Minimal Ghostty-style window chrome */}
      <div
        style={{
          height: 40,
          padding: '0 18px',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          borderBottom: '1px solid rgba(255,255,255,0.06)',
          backgroundColor: 'rgba(255,255,255,0.02)',
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', gap: 8 }}>
          <div style={{ width: 11, height: 11, borderRadius: 99, backgroundColor: '#FF5F56' }} />
          <div style={{ width: 11, height: 11, borderRadius: 99, backgroundColor: '#FFBD2E' }} />
          <div style={{ width: 11, height: 11, borderRadius: 99, backgroundColor: '#27C93F' }} />
        </div>
        <div
          style={{
            fontSize: 13,
            color: 'rgba(255,255,255,0.45)',
            letterSpacing: '0.03em',
          }}
        >
          {title}
        </div>
        <div style={{ width: 52 }} />
      </div>

      {/* Terminal viewport */}
      <div
        style={{
          flex: 1,
          display: 'flex',
          flexDirection: 'column',
          minHeight: 0,
          position: 'relative',
        }}
      >
        {children}
      </div>
    </div>
  );
};
