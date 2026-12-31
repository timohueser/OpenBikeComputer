#if os(iOS)
import MapLibre
import UIKit

/// A pin on the map. A press and hold picks it up when it can move.
final class PlannerPinView: MLNAnnotationView {
    private let drawing = UIImageView()
    var isSelectedPin = false
    private let lift = UIImpactFeedbackGenerator(style: .medium), land = UIImpactFeedbackGenerator(style: .rigid)
    var image: UIImage? {
        didSet { drawing.image = image; frame.size = image?.size ?? .zero; drawing.frame = bounds }
    }
    /// The point under the dropped pin, in its superview's space.
    var onDrop: ((CGPoint) -> Void)?
    // A press this long picks the pin up; a shorter one pans the map. MapLibre's own drag drops a pin whose first
    // move is quick, so the press moves it.
    private lazy var press = {
        let press = UILongPressGestureRecognizer(target: self, action: #selector(carry))
        press.minimumPressDuration = 0.3
        return press
    }()
    /// From the finger to the centre of the pin that it holds.
    private var hold = CGVector.zero
    var canMove = false {
        didSet {
            guard canMove != oldValue else { return }
            if canMove { addGestureRecognizer(press) } else { removeGestureRecognizer(press) }
        }
    }
    override init(reuseIdentifier: String?) { super.init(reuseIdentifier: reuseIdentifier); addSubview(drawing) }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func prepareForReuse() {
        super.prepareForReuse()
        onDrop = nil
        canMove = false
        isSelectedPin = false
    }

    /// `pops` lets the face grow into place, for a pin that has just been chosen.
    func show(_ image: UIImage, pops: Bool) {
        self.image = image
        guard pops, !UIAccessibility.isReduceMotionEnabled else { return }
        drawing.transform = CGAffineTransform(scaleX: 0.8, y: 0.8)
        UIView.animate(springDuration: 0.3, bounce: 0.4, options: .allowUserInteraction) { self.drawing.transform = .identity }
    }

    @objc private func carry(_ press: UILongPressGestureRecognizer) {
        let finger = press.location(in: superview)
        switch press.state {
        case .began:
            hold = CGVector(dx: center.x - finger.x, dy: center.y - finger.y)
            // The map leaves a view with a drag state where it is.
            setDragState(.dragging, animated: false)
            superview?.bringSubviewToFront(self)
            lift.impactOccurred(); land.prepare()
            UIView.animate(springDuration: 0.25, bounce: 0.35) {
                self.drawing.transform = CGAffineTransform(scaleX: 1.45, y: 1.45)
                self.drawing.layer.shadowOpacity = 0.3
            }
        case .changed:
            center = CGPoint(x: finger.x + hold.dx, y: finger.y + hold.dy)
        default:
            let dropped = center
            UIView.animate(springDuration: 0.25, bounce: 0.3) {
                self.drawing.transform = .identity
                self.drawing.layer.shadowOpacity = 0
            }
            if press.state == .ended { land.impactOccurred(intensity: 0.7); onDrop?(dropped) }
            setDragState(.none, animated: false)
        }
    }

    /// MapLibre counts from the top of the map, not of the screen.
    override var accessibilityFrame: CGRect {
        get { UIAccessibility.convertToScreenCoordinates(bounds, in: self) }
        set {}
    }
}
#endif
