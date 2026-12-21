import SwiftUI
import SceneKit
import OBCDomain
import OBCUI

struct TrailView: View {
    let journey: Journey
    @State var fraction: Double
    @State private var date = Calendar.current.date(bySettingHour: 14, minute: 0, second: 0, of: Date()) ?? Date()
    @State private var weather = "Clear"
    @State private var settings = false
    @State private var zoom: CGFloat = 1
    @GestureState private var scaling = 1.0
    @State private var angle = 0.18
    @State private var tilt = 0.49
    @GestureState private var drag = CGSize.zero
    @State private var visible = true

    var body: some View {
        let line = PathMetrics(journey)
        let index = line.index(fraction)
        let coordinate = journey.line[index].coordinate
        VStack(spacing: 0) {
            Header("TrailView", back: true) {
                Button { settings.toggle() } label: {
                    HStack(spacing: 5) {
                        Image(systemName: weather == "Clear" ? "sun.max" : "cloud")
                        Text(date.formatted(.dateTime.day().month(.abbreviated).hour().minute()))
                        Image(systemName: "chevron.down")
                    }.font(.footnote.bold()).padding(.horizontal, 10)
                }.buttonStyle(Key(height: 41))
            }
            if Terrain.contains(coordinate) {
                Terrain(journey: journey, index: index, date: date, weather: weather,
                        yaw: angle - drag.width / 130, tilt: min(1.43,max(0.23,tilt + drag.height/350)),
                        zoom: min(4,max(0.65,zoom * scaling)), visible: visible)
                    .gesture(DragGesture().updating($drag) { v,s,_ in s = v.translation }.onEnded {
                        angle -= $0.translation.width/130
                        tilt = min(1.43,max(0.23,tilt + $0.translation.height/350))
                    })
                    .simultaneousGesture(MagnifyGesture().updating($scaling) { v,s,_ in s = v.magnification }.onEnded {
                        zoom = max(0.65,min(4,zoom * $0.magnification))
                    })
                    .overlay(alignment: .topTrailing) {
                        Button { visible.toggle() } label: { Glyph(visible ? "eye" : "eye.slash","Toggle route") }
                            .buttonStyle(Key()).padding()
                    }
                    .overlay(alignment: .bottomLeading) {
                        Text("© OpenStreetMap · swisstopo").font(.caption2).padding(4).background(Ink.surface.opacity(0.9))
                    }
            } else {
                ContentUnavailableView("Outside the terrain sample",systemImage: "mountain.2",
                    description: Text("This preview covers Sarnen to Meiringen."))
            }
            HStack {
                Text(Fmt.km(fraction * journey.distance)).bold()
                Spacer()
                Text(Fmt.m(journey.line[index].height ?? 0))
            }.padding(.horizontal).padding(.top, 10).monospacedDigit()
            Profile(journey: journey, fraction: Binding(get: { fraction }, set: { fraction = $0 ?? 0 }))
                .frame(height: 106).padding(12)
        }.background(Ink.surface)
        .sheet(isPresented: $settings) {
            NavigationStack {
                Form {
                    DatePicker("Light",selection: $date)
                    Strip([("Clear","Clear"),("Cloud","Cloudy"),("Fog","Fog")], $weather)
                }
                .navigationTitle("Light & weather").navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Done") { settings = false } }
            }.presentationDetents([.height(265),.large])
        }
    }
}

private struct Terrain: UIViewRepresentable {
    let journey: Journey
    let index: Int
    let date: Date
    let weather: String
    let yaw: CGFloat
    let tilt: CGFloat
    let zoom: CGFloat
    let visible: Bool

    private static func position(_ p: Coordinate) -> CGPoint {
        let a = Atlas.point(p, origin: Coordinate(latitude: 46.81, longitude: 8.205))
        return .init(x: a.x + 730, y: a.y + 865)
    }
    static func contains(_ p: Coordinate) -> Bool {
        let v = position(p)
        return (0...1456).contains(v.x) && (0...1728).contains(v.y)
    }

    class Coordinator {
        let camera = SCNNode()
        let sun = SCNNode()
        let ambient = SCNNode()
        let material = SCNMaterial()
        var texture: UIImage?
        var plain: UIImage?
        var heights: [UInt16] = []
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> SCNView {
        let view = SCNView()
        let scene = SCNScene(), state = context.coordinator
        view.scene = scene
        guard let file = Bundle.main.url(forResource: "Heights",withExtension: "bin"),
              let data = try? Data(contentsOf: file), data.count == 183*217*2 else { return view }
        state.heights = data.withUnsafeBytes { Array($0.bindMemory(to: UInt16.self)) }
        let w = 183, h = 217
        var vertices: [SCNVector3] = [], uv: [CGPoint] = [], indices: [UInt32] = [], normals: [SCNVector3] = []
        func height(_ x: Int, _ y: Int) -> Float {
            Float(state.heights[min(h-1,max(0,y))*w+min(w-1,max(0,x))])/24
        }
        for y in 0..<h {
            for x in 0..<w {
                vertices.append(.init(Float(8*x),height(x,y),Float(8*y)))
                normals.append(.init(height(x-1,y)-height(x+1,y),16,height(x,y-1)-height(x,y+1)))
                uv.append(.init(x: Double(x)/182,y: Double(y)/216))
                if y+1 < h && x+1 < w {
                    let i = UInt32(y*w+x), r = UInt32(w)
                    indices += [i,i+r,i+1,i+1,i+r,i+r+1]
                }
            }
        }
        let mesh = SCNGeometry(sources: [.init(vertices: vertices),.init(normals: normals),.init(textureCoordinates: uv)],
                               elements: [.init(indices: indices, primitiveType: .triangles)])
        state.plain = Atlas.image("Landcover")
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        state.texture = UIGraphicsImageRenderer(size: .init(width: 2920,height: 3460), format: format).image { _ in
            state.plain?.draw(in: CGRect(x: 0,y: 0,width: 2920,height: 3460))
            let path = UIBezierPath()
            for (i,p) in journey.line.enumerated() {
                let v = Self.position(p.coordinate)
                let q = CGPoint(x: v.x*2,y: v.y*2)
                if i == 0 { path.move(to: q) } else { path.addLine(to: q) }
            }
            path.lineJoinStyle = .round
            UIColor.white.setStroke(); path.lineWidth = 6; path.stroke()
            UIColor(Ink.route).setStroke(); path.lineWidth = 3.8; path.stroke()
        }
        state.material.lightingModel = .lambert
        state.material.isDoubleSided = true
        mesh.materials = [state.material]
        scene.rootNode.addChildNode(SCNNode(geometry: mesh))
        state.camera.camera = SCNCamera()
        state.camera.camera?.zFar = 2700
        state.camera.camera?.fieldOfView = 58
        state.sun.light = SCNLight(); state.sun.light?.type = .directional
        state.ambient.light = SCNLight(); state.ambient.light?.type = .ambient
        for n in [state.camera,state.sun,state.ambient] { scene.rootNode.addChildNode(n) }
        view.pointOfView = state.camera
        return view
    }

    func updateUIView(_ view: SCNView, context: Context) {
        let c = context.coordinator
        guard !c.heights.isEmpty else { return }
        let point = Self.position(journey.line[index].coordinate)
        let ground = CGFloat(c.heights[Int(point.y/8)*183+Int(point.x/8)])/24 + 3
        let radius = 158/zoom
        let theta = yaw + (point.y < 800 ? .pi : 0)
        c.camera.position = SCNVector3(point.x - sin(theta)*cos(tilt)*radius,
                                      ground + sin(tilt)*radius,point.y + cos(theta)*cos(tilt)*radius)
        c.camera.look(at: SCNVector3(point.x,ground,point.y))
        c.material.diffuse.contents = visible ? c.texture : c.plain
        let cal = Calendar.current
        let hour = Double(cal.component(.hour,from: date)) + Double(cal.component(.minute,from: date))/60
        let angle = (hour-6) * Double.pi / 12
        let season = sin(Double(cal.ordinality(of: .day,in: .year,for: date) ?? 0)/365*2 * .pi - 1.4)
        let sun = min(1.0,max(0.0,sin(angle) + season*0.23))
        let sky = UIColor(red: 0.18+0.58*sun,green: 0.19+0.68*sun,blue: 0.34+0.59*sun,alpha: 1)
        c.sun.eulerAngles = SCNVector3(-max(0.1,sun),angle,0)
        c.sun.light?.intensity = weather == "Clear" ? 890*sun : 245*sun
        c.ambient.light?.intensity = 215+sun*480
        view.scene?.background.contents = sky
        view.scene?.fogColor = sky
        view.scene?.fogStartDistance = 130
        view.scene?.fogEndDistance = weather == "Fog" ? 280 : 700
    }
}
