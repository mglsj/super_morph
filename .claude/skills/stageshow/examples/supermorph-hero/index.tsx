import { Avatar, Badge, Bar, Row, Stage, Text, Window } from '../../kit'
import './hero.css'

// SuperMorph's dashboard as a README hero: the window is pinned top-left and
// runs off the right and bottom; a satellite card (what a phone sees in the
// F-Droid repo) straddles its right edge. Real words only on the three builds
// and the satellite; bars for everything the crop takes.
const NAV = ['Dashboard', 'Apps', 'Patch sources', 'Builds', 'Settings']

const BUILDS: { name: string; sub: string; tone: 'success' | 'accent'; label: string; when: string }[] = [
  { name: 'Spotify', sub: '9.0.58 · 8 patches', tone: 'accent', label: 'Building', when: 'now' },
  { name: 'YouTube', sub: '20.14.43 · 36 patches', tone: 'success', label: 'Built', when: '2 min ago' },
]

export default function SuperMorphHero() {
  return (
    <Stage width={880} height={440} className="sm-hero">
      {() => (
        <>
          <Window url="supermorph.lan:8080" className="sm-window">
            <aside className="sm-sidebar">
              <Text className="sm-brand">SuperMorph</Text>
              {NAV.map((label, i) => (
                <div key={label} className="sm-nav" data-on={i === 0 || undefined}>
                  <Bar w={11} h={11} r={3} tone={i === 0 ? 4 : 3} />
                  <Text className="sm-nav__label">{label}</Text>
                </div>
              ))}
            </aside>
            <div className="sm-main">
              <Text className="sm-title">Dashboard</Text>
              <Text className="sm-sub">Latest builds and the key they are signed with.</Text>
              <Text className="sm-section">Recent builds</Text>
              <div className="sm-list">
                {BUILDS.map((b) => (
                  <Row
                    key={b.name}
                    pad={0}
                    className="sm-row"
                    lead={<Avatar name={b.name} tone={b.tone === 'accent' ? 'accent' : undefined} size={26} />}
                    title={<Text className="sm-name">{b.name}</Text>}
                    subtitle={<Text className="sm-meta">{b.sub}</Text>}
                  >
                    <Text className="sm-when">{b.when}</Text>
                    <Badge tone={b.tone} dot>{b.label}</Badge>
                  </Row>
                ))}
                {[70, 56, 64, 60].map((w, i) => (
                  <Row key={i} pad={0} className="sm-row" lead={<Bar w={26} h={26} r={13} tone={2} />} title={<Bar w={w + 20} tone={3} />} subtitle={<Bar w={w} h={5} tone={2} />}>
                    <Bar w={44} tone={2} />
                  </Row>
                ))}
              </div>
            </div>
          </Window>

          <div className="sm-repo">
            <div className="sm-repo__head">
              <Text className="sm-repo__title">Updates</Text>
              <Text className="sm-repo__src">your F-Droid repo</Text>
            </div>
            {['YouTube', 'Reddit'].map((n, i) => (
              <div key={n} className="sm-repo__row">
                <Avatar name={n} size={22} />
                <div className="sm-repo__who">
                  <Text className="sm-repo__name">{n}</Text>
                  <Bar w={i ? 44 : 56} h={5} tone={2} />
                </div>
                <Text className="sm-repo__btn">Update</Text>
              </div>
            ))}
          </div>
        </>
      )}
    </Stage>
  )
}
