import type { ReactNode } from 'react'

type IconName = 'search' | 'mic' | 'pause' | 'layers' | 'sliders' | 'film' | 'wave' | 'grid' | 'play' | 'chevron' | 'spark' | 'folder' | 'dots' | 'plus' | 'zoom' | 'close'

export function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  const common = { width: size, height: size, viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', strokeWidth: 1.65, strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const, 'aria-hidden': true as const }
  const paths: Record<IconName, ReactNode> = {
    search: <><circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/></>,
    mic: <><rect x="9" y="2" width="6" height="13" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v4m-4 0h8"/></>,
    pause: <path d="M7 5h3v14H7zm7 0h3v14h-3z" fill="currentColor" stroke="none"/>,
    layers: <><path d="m12 3 9 5-9 5-9-5 9-5Z"/><path d="m3 12 9 5 9-5M3 16l9 5 9-5"/></>,
    sliders: <><path d="M4 21v-7m0-4V3m8 18v-9m0-4V3m8 18v-5m0-4V3M2 14h4m4-6h4m4 6h4"/></>,
    film: <><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 4v16M17 4v16M3 9h4m-4 6h4m10-6h4m-4 6h4"/></>,
    wave: <path d="M3 12h2l2-7 4 14 4-12 2 9 2-4h2"/>,
    grid: <><rect x="3" y="3" width="8" height="8" rx="1.5"/><rect x="13" y="3" width="8" height="8" rx="1.5"/><rect x="3" y="13" width="8" height="8" rx="1.5"/><rect x="13" y="13" width="8" height="8" rx="1.5"/></>,
    play: <path d="m8 5 11 7-11 7V5Z" fill="currentColor" stroke="none"/>,
    chevron: <path d="m7 10 5 5 5-5"/>,
    spark: <><path d="m12 3 1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8L12 3Z"/><path d="m19 15 .8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8L19 15Z"/></>,
    folder: <><path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v10H3V7Z"/><path d="M3 10h18"/></>,
    dots: <><circle cx="5" cy="12" r="1" fill="currentColor"/><circle cx="12" cy="12" r="1" fill="currentColor"/><circle cx="19" cy="12" r="1" fill="currentColor"/></>,
    plus: <><path d="M12 5v14M5 12h14"/></>,
    zoom: <><circle cx="10.8" cy="10.8" r="6.8"/><path d="m16 16 5 5M8 10.8h5.6"/></>,
    close: <><path d="m6 6 12 12M18 6 6 18"/></>,
  }
  return <svg {...common}>{paths[name]}</svg>
}

export function PanelHeading({ icon, title }: { icon: ReactNode; title: string }) {
  return <div className="panel-heading"><span className="panel-heading-icon">{icon}</span><strong>{title}</strong><span className="panel-heading-spacer"/><button className="small-icon" aria-label={`${title} options`}><Icon name="dots" size={16}/></button></div>
}
export function InspectorSection({ title, children }: { title: string; children: ReactNode }) { return <section className="inspector-section"><div className="section-title">{title}<span/></div>{children}</section> }
export function PropertyRow({ label, children }: { label: string; children: ReactNode }) { return <div className="property-row"><span>{label}</span>{children}</div> }
