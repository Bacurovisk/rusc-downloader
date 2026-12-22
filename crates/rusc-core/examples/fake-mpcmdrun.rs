//! Imitação do `MpCmdRun.exe` para os testes (`tests/download.rs`): decide o
//! resultado pelo nome do arquivo.

use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let expected = ["-Scan", "-ScanType", "3", "-DisableRemediation", "-File"];
    if args.len() != 6 || args[..5] != expected {
        println!("CmdTool: Failed with hr = 0x80070667. Check o log");
        exit(2);
    }
    let file = &args[5];
    std::thread::sleep(std::time::Duration::from_millis(200));
    if file.contains("virus") {
        println!("Threat                  : Virus:DOS/EICAR_Test_File");
        exit(2);
    }
    if file.contains("quarentena") {
        std::fs::remove_file(file).expect("apagar");
    }
}
