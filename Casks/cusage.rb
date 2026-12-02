cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.2.0"
  sha256 arm:   "8e2d7660ced4a1c8f711c26134defb5af1625411765f6fcee5e34b1d289cd2a1",
         intel: "472a6f932853496324ff4d59443fd45ae0bc645ad35a473ed11106d628ecea48"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
