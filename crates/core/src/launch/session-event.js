// macOS JavaScript for Automation, invoked with a verified profile PID.
ObjC.import('AppKit');

function run(args) {
    const pid = Number(args[0]);
    const program = args[1];
    const url = args[2];
    const deadline = Date.now() + 10000;
    let app;
    do {
        app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(pid);
        if (app && !app.isNil() && !app.isTerminated && app.isFinishedLaunching) break;
        delay(0.1);
    } while (Date.now() < deadline);
    if (!app || app.isNil() || app.isTerminated || !app.isFinishedLaunching ||
        ObjC.unwrap(app.executableURL.path) !== program) throw Error('Profile window unavailable');
    if (!url) return;

    // kInternetEventClass / kAEGetURL and keyDirectObject. Address the event
    // to this process instead of asking Launch Services to resolve the scheme.
    const desc = $.NSAppleEventDescriptor;
    const target = desc.descriptorWithProcessIdentifier(pid);
    const event = desc.appleEventWithEventClassEventIDTargetDescriptorReturnIDTransactionID(
        0x4755524c, 0x4755524c, target, -1, 0
    );
    event.setParamDescriptorForKeyword(desc.descriptorWithString(url), 0x2d2d2d2d);
    const err = Ref();
    const reply = event.sendEventWithOptionsTimeoutError(0x13, 5, err);
    if (err[0] && !err[0].isNil() && Number(err[0].code) === -1743)
        throw Error('AUTOMATION_DENIED');
    if (!reply || reply.isNil() || (err[0] && !err[0].isNil())) throw Error('Session link delivery failed');
    const failure = reply.paramDescriptorForKeyword(0x6572726e); // keyErrorNumber
    if (failure && !failure.isNil() && failure.int32Value === -1743) throw Error('AUTOMATION_DENIED');
    if (failure && !failure.isNil() && failure.int32Value !== 0) throw Error('Session link rejected');
}
