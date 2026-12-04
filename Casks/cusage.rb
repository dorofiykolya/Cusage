cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.11.0"
  sha256 arm:   "17655d826fab8a57f2583a5be2c5ff293a5422db8e891e1ba979f976988ceb91",
         intel: "7a1dbbfb6da49408ccdf9a1807268085149dfcd7e57fac41273bac95e963167c"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
