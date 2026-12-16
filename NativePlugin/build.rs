//! After Effects PiPL resource for the native Windows effect.
fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() { return; }
    use pipl::*;
    pipl::plugin_build(vec![
        Property::Kind(PIPLType::AEEffect),
        Property::Name("VHS.M"),
        Property::Category("VHS.M"),
        Property::CodeWin64X86("EffectMain"),
        Property::AE_PiPL_Version { major: 2, minor: 0 },
        Property::AE_Effect_Spec_Version { major: 13, minor: 28 },
        Property::AE_Effect_Version { version: 0, subversion: 1, bugversion: 0, stage: Stage::Develop, build: 1 },
        Property::AE_Effect_Info_Flags(0),
        Property::AE_Effect_Global_OutFlags(OutFlags::NonParamVary | OutFlags::WideTimeInput),
        Property::AE_Effect_Global_OutFlags_2(OutFlags2::SupportsSmartRender | OutFlags2::AutomaticWideTimeInput),
        Property::AE_Effect_Match_Name("VHS.M"),
        Property::AE_Reserved_Info(8),
        Property::AE_Effect_Support_URL("https://github.com/vamprieieuu/VHS.M"),
    ]);
}
