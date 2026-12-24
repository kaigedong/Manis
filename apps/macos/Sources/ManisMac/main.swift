import CManisFFI
import Darwin
import SwiftUI

// Dispatch headless Agent CLI & stdio MCP subcommands before initializing AppKit or WindowServer.
let cliExitCode = manis_try_run_cli()
if cliExitCode >= 0 {
    Darwin.exit(cliExitCode)
}

ManisMacApp.main()
