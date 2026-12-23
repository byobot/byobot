// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import Combine
import CoreBluetooth
import Foundation

/// A Bluetooth heart rate strap: finding one, remembering it, and its beats per minute during a workout.
@MainActor
final class Strap: NSObject, ObservableObject {
    struct Device: Identifiable, Equatable, Codable {
        var id: UUID
        var name: String
    }

    /// The strap you picked.
    @Published private(set) var device: Device?
    @Published private(set) var found: [Device] = []
    @Published private(set) var searching = false
    /// Nil with no strap on.
    @Published private(set) var bpm: Int?
    /// Why Bluetooth can't be used, to show.
    @Published private(set) var problem: String?
    var onBeat: ((Int) -> Void)?

    private var central: CBCentralManager?
    private var peripherals: [UUID: CBPeripheral] = [:]
    private var following = false
    private var heardAt: Date?

    nonisolated private static let service = CBUUID(string: "180D")
    nonisolated private static let measurement = CBUUID(string: "2A37")
    private static let key = "strap"

    override init() {
        super.init()
        device = UserDefaults.standard.data(forKey: Self.key).flatMap { try? JSONDecoder().decode(Device.self, from: $0) }
        #if DEBUG
        if Launch.requested().contains(.strap) { device = Device(id: UUID(), name: "Example strap") }
        #endif
    }

    /// Look for straps nearby. The first time, iOS asks whether byobot may use Bluetooth.
    func search() {
        found = []
        searching = true
        powerUp()
    }

    func stopSearching() {
        searching = false
        central?.stopScan()
    }

    func pick(_ picked: Device) {
        stopSearching()
        device = picked
        UserDefaults.standard.set(try? JSONEncoder().encode(picked), forKey: Self.key)
        follow(true)
    }

    func forget() {
        follow(false)
        device = nil
        UserDefaults.standard.removeObject(forKey: Self.key)
    }

    /// Stay connected to your strap, as during a workout, or let it go.
    func follow(_ on: Bool) {
        guard on != following, device != nil else { return }
        following = on
        if on {
            #if DEBUG
            if Launch.requested().contains(.strap) { return pretend() }
            #endif
            powerUp()
        } else {
            for peripheral in peripherals.values where peripheral.state != .disconnected {
                central?.cancelPeripheralConnection(peripheral)
            }
            bpm = nil
        }
    }

    /// Drop a reading the strap hasn't renewed, as when it comes off.
    func tick(now: Date) {
        if let heardAt, now.timeIntervalSince(heardAt) > 10, bpm != nil { bpm = nil }
    }

    private func heard(_ value: Int?) {
        heardAt = Date()
        bpm = value
        if let value { onBeat?(value) }
    }

    private func powerUp() {
        if central == nil { central = CBCentralManager(delegate: self, queue: .main) } else { resume() }
    }

    /// Scan and connect as wanted, now that Bluetooth is on.
    private func resume() {
        guard let central, central.state == .poweredOn else { return }
        if searching { central.scanForPeripherals(withServices: [Self.service]) }
        guard following, let id = device?.id,
              let peripheral = peripherals[id] ?? central.retrievePeripherals(withIdentifiers: [id]).first else { return }
        peripherals[id] = peripheral
        peripheral.delegate = self
        central.connect(peripheral)
    }

    #if DEBUG
    /// A strap for the simulator, which has no Bluetooth.
    private func pretend() {
        Task {
            var beat = 0
            while following {
                heard([148, 149, 151, 152, 151, 150][beat % 6])
                beat += 1
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }
    #endif
}

extension Strap: CBCentralManagerDelegate {
    nonisolated func centralManagerDidUpdateState(_ central: CBCentralManager) {
        let state = central.state
        MainActor.assumeIsolated {
            problem = switch state {
            case .poweredOff: "Bluetooth is off."
            case .unauthorized: "Allow Bluetooth for byobot in the iPhone's Settings."
            case .unsupported: "This device has no Bluetooth."
            default: nil
            }
            if state != .poweredOn { bpm = nil }
            resume()
        }
    }

    nonisolated func centralManager(_ central: CBCentralManager, didDiscover peripheral: CBPeripheral,
                                    advertisementData: [String: Any], rssi RSSI: NSNumber) {
        let name = advertisementData[CBAdvertisementDataLocalNameKey] as? String ?? peripheral.name ?? "Heart rate strap"
        MainActor.assumeIsolated {
            peripherals[peripheral.identifier] = peripheral
            guard !found.contains(where: { $0.id == peripheral.identifier }) else { return }
            found.append(Device(id: peripheral.identifier, name: name))
        }
    }

    nonisolated func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        peripheral.discoverServices([Self.service])
    }

    nonisolated func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral,
                                    error: (any Error)?) {
        MainActor.assumeIsolated {
            guard peripheral.identifier == device?.id || !following else { return }
            bpm = nil
            resume()
        }
    }
}

extension Strap: CBPeripheralDelegate {
    nonisolated func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: (any Error)?) {
        for service in peripheral.services ?? [] {
            peripheral.discoverCharacteristics([Self.measurement], for: service)
        }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService,
                                error: (any Error)?) {
        for characteristic in service.characteristics ?? [] { peripheral.setNotifyValue(true, for: characteristic) }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic,
                                error: (any Error)?) {
        let value = characteristic.value.flatMap(HeartRate.bpm)
        MainActor.assumeIsolated { heard(value) }
    }
}
