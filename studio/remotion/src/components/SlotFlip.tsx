import React from 'react';
import { FONT_MONO } from '../brand';

export interface SlotFlipProps {
  items: readonly string[];
  /** Continuous float index across `items` (e.g. 0 -> 1 -> 2 -> 3) */
  index: number;
  /** Fixed pixel height of each slot row (also the clipped viewport height) */
  itemHeight: number;
  /** Horizontal alignment inside the slot */
  align?: 'left' | 'center' | 'right';
  style?: React.CSSProperties;
}

export const SlotFlip: React.FC<SlotFlipProps> = ({
  items,
  index,
  itemHeight,
  align = 'left',
  style,
}) => {
  const maxIndex = Math.max(0, items.length - 1);
  const clamped = Math.max(0, Math.min(maxIndex, index));
  const offsetY = -clamped * itemHeight;

  const justifyContent =
    align === 'right' ? 'flex-end' : align === 'center' ? 'center' : 'flex-start';

  return (
    <div
      style={{
        display: 'inline-block',
        height: itemHeight,
        overflow: 'hidden',
        verticalAlign: 'middle',
        fontFamily: FONT_MONO,
        ...style,
      }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          transform: offsetY === 0 ? 'none' : `translateY(${offsetY}px)`,
        }}
      >
        {items.map((item, idx) => (
          <div
            key={`${idx}-${item}`}
            style={{
              height: itemHeight,
              lineHeight: `${itemHeight}px`,
              display: 'flex',
              alignItems: 'center',
              justifyContent,
              whiteSpace: 'nowrap',
            }}
          >
            {item}
          </div>
        ))}
      </div>
    </div>
  );
};
