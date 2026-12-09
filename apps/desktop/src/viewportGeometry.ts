import type { ViewportRect } from './types/bindings'
import type { PreviewAspect } from './stores/workspace'

/** Convert the preview's viewport-relative CSS bounds to the native window's logical client coordinates. */
export function toViewportRect(
  bounds: Pick<DOMRectReadOnly, 'left' | 'top' | 'width' | 'height'>,
  dpiScale: number,
) {
  const scale = Number.isFinite(dpiScale) && dpiScale > 0 ? dpiScale : 1
  return {
    x: Math.max(0, Math.round(bounds.left)),
    y: Math.max(0, Math.round(bounds.top)),
    width: Math.max(0, Math.round(bounds.width)),
    height: Math.max(0, Math.round(bounds.height)),
    dpiScale: scale,
  } satisfies ViewportRect
}

/** Numeric width/height ratio for each fixed aspect mode. `FIT` is handled separately. */
const aspectRatio: Record<Exclude<PreviewAspect, 'FIT'>, number> = {
  '16:9': 16 / 9,
  '9:16': 9 / 16,
  '1:1': 1,
}

export type AspectFrame = {
  /** Offset of the preview frame from the container's left edge, in CSS pixels. */
  offsetX: number
  /** Offset of the preview frame from the container's top edge, in CSS pixels. */
  offsetY: number
  width: number
  height: number
}

/**
 * Fit a preview frame of the requested aspect inside a container box.
 *
 * The frame is centred inside the container and never exceeds it, so switching
 * aspect modes only ever shrinks the native render rectangle. A degenerate
 * container (zero or negative extent) yields a zero-sized frame, which the
 * native renderer treats as "nothing to draw".
 */
export function aspectFrame(
  aspect: PreviewAspect,
  container: Pick<DOMRectReadOnly, 'width' | 'height'>,
): AspectFrame {
  const containerWidth = Math.max(0, container.width)
  const containerHeight = Math.max(0, container.height)
  if (containerWidth === 0 || containerHeight === 0) {
    return { offsetX: 0, offsetY: 0, width: 0, height: 0 }
  }

  if (aspect === 'FIT') {
    return {
      offsetX: 0,
      offsetY: 0,
      width: containerWidth,
      height: containerHeight,
    }
  }

  const ratio = aspectRatio[aspect]
  let width = containerWidth
  let height = width / ratio
  if (height > containerHeight) {
    height = containerHeight
    width = height * ratio
  }

  return {
    offsetX: (containerWidth - width) / 2,
    offsetY: (containerHeight - height) / 2,
    width,
    height,
  }
}
