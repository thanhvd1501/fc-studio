import type { ReactNode } from 'react'

const paths = {
  type: <path d="M4 8V4h16v4M12 4v16m-4 0h8"/>,
  picture: <><rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m4 18 5-5 3 3 5-6 4 5"/></>,
  copy: <><rect x="8" y="8" width="13" height="13" rx="2"/><path d="M16 5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2"/></>,
  expand: <path d="M14 4h6v6m0-6-7 7M4 14v6h6m-6 0 7-7"/>,
  aurora: <><path d="M3 9q5-9 9-3t9 0M3 14q5-9 9-3t9 0M3 19q5-9 9-3t9 0"/></>,
  disc: <><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/><path d="M6 12a6 6 0 0 1 6-6m6 6a6 6 0 0 1-6 6"/></>,
  beams: <path d="m3 5 9 14 9-14M8 3l4 16 4-16M9 21h6"/>,
  scope: <><circle cx="12" cy="12" r="8"/><path d="M12 2v4m0 12v4M2 12h4m12 0h4m-6-4-4 4"/></>,
  search: <><circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/></>,
  mic: <><rect x="9" y="2" width="6" height="13" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v4m-4 0h8"/></>,
  pause: <path d="M7 5h3v14H7zm7 0h3v14h-3z" fill="currentColor" stroke="none"/>,
  layers: <><path d="m12 3 9 5-9 5-9-5 9-5Z"/><path d="m3 12 9 5 9-5M3 16l9 5 9-5"/></>,
  sliders: <><path d="M5 3v9m0 4v5M12 3v4m0 4v10M19 3v11m0 4v3"/><circle cx="5" cy="14" r="2"/><circle cx="12" cy="9" r="2"/><circle cx="19" cy="16" r="2"/></>,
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
  previous: <path d="m15 6-6 6 6 6"/>,
  next: <path d="m9 6 6 6-6 6"/>,
  arrowUpRight: <path d="M5 19 19 5M6 5h13v13"/>,
  skipStart: <path d="M4 5h2v14H4zM20 5 9 12l11 7z" fill="currentColor" stroke="none"/>,
  skipEnd: <path d="M18 5h2v14h-2zM4 5l11 7-11 7z" fill="currentColor" stroke="none"/>,
  replay: <path d="M3 5v6h6M3.5 11a8.5 8.5 0 1 1 2.8 7.4" strokeWidth="2"/>,
  eye: <><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/></>,
  eyeOff: <path d="m3 3 18 18M9.4 5.4A10 10 0 0 1 12 5c6.5 0 10 7 10 7s-.9 1.8-2.7 3.6m-3.4 2.6a10 10 0 0 1-3.9.8c-6.5 0-10-7-10-7s1.3-2.7 4-4.8M10 10a3 3 0 0 0 4 4"/>,
  lock: <><rect x="4" y="10" width="16" height="11" rx="2"/><path d="M7 10V7a5 5 0 0 1 10 0v3M12 14v3"/></>,
  unlock: <><rect x="4" y="10" width="16" height="11" rx="2"/><path d="M7 10V7a5 5 0 0 1 10 0M12 14v3"/></>,
  trash: <path d="M3 6h18M9 6V3h6v3M5 6l1 14q0 1 1 1h10q1 0 1-1l1-14M10 10v7m4-7v7"/>,
}

export function Icon({ name, size = 16 }: { name: keyof typeof paths; size?: number }) {
  return (
    <svg data-icon={name} width={size} height={size} viewBox="0 0 24 24" fill="none"
      stroke="currentColor" strokeWidth={1.65} strokeLinecap="round" strokeLinejoin="round"
      aria-hidden="true" focusable="false">
      {paths[name]}
    </svg>
  )
}

export function PanelHeading({ icon, title }: { icon: ReactNode; title: string }) {
  return <div className="panel-heading"><span className="panel-heading-icon">{icon}</span><strong>{title}</strong><span className="panel-heading-spacer"/><button className="small-icon" aria-label={`${title} options`}><Icon name="dots" size={16}/></button></div>
}
export function InspectorSection({ title, children }: { title: string; children: ReactNode }) { return <section className="inspector-section"><div className="section-title">{title}<span/></div>{children}</section> }
export function PropertyRow({ label, children }: { label: string; children: ReactNode }) { return <div className="property-row"><span>{label}</span>{children}</div> }
