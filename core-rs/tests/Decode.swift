import Foundation

@main
struct Decode {
    static func main() throws {
        let data = FileHandle.standardInput.readDataToEndOfFile()
        let decoder = JSONDecoder()
        var inspected: [RomInspectItem] = []
        var systemActions: [StorePackage.CardAction] = []
        var ordinaryActions: [StorePackage.CardAction] = []
        var verified = 0
        var plain = 0
        for line in data.split(separator: 10) {
            let obj = try JSONSerialization.jsonObject(with: line) as! [String: Any]
            switch obj {
            case _ where obj["event"] != nil:
                let event = try decoder.decode(StreamEvent.self, from: line)
                if let paths = obj["files"] as? [String], obj["written"] != nil {
                    precondition(event.writtenPaths == paths)
                    precondition(event.rollbackId == obj["rollback_id"] as? String)
                } else if let files = obj["files"] as? [[String: Any]] {
                    precondition(event.files?.count == files.count)
                }
                if let outputs = event.outputs, event.ok == true,
                   let src = inspected.first(where: { $0.rsaStatus == "restorable" }),
                   let good = inspected.first(where: { $0.rsaStatus == "valid" }) {
                    precondition(!good.verifiedRestoration(in: outputs))
                    precondition(!src.verifiedRestoration(in: []))
                    if outputs.count == 1 {
                        precondition(src.verifiedRestoration(in: outputs))
                        var object = (obj["outputs"] as! [[String: Any]])[0]
                        object["restored_sig_valid"] = false
                        let altered = try decoder.decode(SplitOutputItem.self, from: JSONSerialization.data(withJSONObject: object))
                        precondition(!src.verifiedRestoration(in: [altered]))
                        verified += 1
                    } else {
                        plain += 1
                    }
                }
            case _ where obj["nro_only"] != nil:
                _ = try decoder.decode(StoreUninstallResponse.self, from: line)
            case _ where obj["total_count"] != nil:
                let catalog = try decoder.decode(StoreCatalogResponse.self, from: line)
                for pkg in catalog.items {
                    if pkg.name == "kaihen" {
                        precondition(pkg.isSystem && !pkg.canInstall)
                        systemActions.append(pkg.cardAction)
                    } else if pkg.name == "example" {
                        ordinaryActions.append(pkg.cardAction)
                    }
                }
            case _ where obj["freed_bytes"] != nil:
                _ = try decoder.decode(StoreCacheClearResponse.self, from: line)
            case _ where obj["mode_label"] != nil:
                _ = try decoder.decode(AlbumListResponse.self, from: line)
            case _ where obj["items"] != nil:
                inspected += try decoder.decode(InspectResponse.self, from: line).items
            case _ where obj["new_name"] != nil:
                _ = try decoder.decode(RenameResponse.self, from: line)
            case _ where obj["ftp_ready"] != nil:
                _ = try decoder.decode(DeviceStatusResponse.self, from: line)
            case _ where obj["usb_devices"] != nil:
                _ = try decoder.decode(UsbProbeResponse.self, from: line)
            case _ where obj["homes"] != nil:
                _ = try decoder.decode(SwitchOverviewResponse.self, from: line)
            case _ where obj["configs"] != nil:
                _ = try decoder.decode(BackupListResponse.self, from: line)
            case _ where obj["entries"] != nil:
                _ = try decoder.decode(FsListResponse.self, from: line)
            case _ where obj["text"] != nil:
                _ = try decoder.decode(FsReadTextResponse.self, from: line)
            default:
                _ = try decoder.decode(StreamEvent.self, from: line)
            }
        }
        if CommandLine.arguments.contains("--check-restorations") {
            precondition(verified >= 3 && plain >= 1)
        }
        if CommandLine.arguments.contains("--check-store-cards") {
            // No scan, current version, older version, missing system.json.
            precondition(systemActions == [.download, .installed, .manualUpdate, .download])
            precondition(ordinaryActions == [.install, .update, .update, .update])
            print("Store card actions OK, manual and automatic updates remain separate")
        }
    }
}
