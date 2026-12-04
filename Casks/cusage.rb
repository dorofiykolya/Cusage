cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.11.3"
  sha256 arm:   "25b359c889f76edb54fb90e593cab6c342d5fb97a58941241c3997e686250efa",
         intel: "5c49227bf63017bbc90d93468277042bfaeecc2bc4c376d628a52d3b3376dfe9"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
