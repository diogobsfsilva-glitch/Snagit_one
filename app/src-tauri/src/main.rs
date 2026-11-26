// Em release, não abrir uma consola no Windows. O autoteste grava o relatório em %TEMP%.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    recorte_lib::run()
}
